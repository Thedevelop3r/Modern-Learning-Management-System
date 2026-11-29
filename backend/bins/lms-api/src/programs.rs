//! Programs (PLAN.md §4): what students are admitted to, such as a degree or
//! a school grade. Departments offer programs; a program without one is
//! organisation-wide.

use axum::Json;
use axum::extract::{Path, Query};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts;
use crate::audit;
use crate::authz::Access;
use crate::courses;
use crate::structure::normalise_code;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_programs, create_program))
        .routes(routes!(update_program, delete_program))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Program {
    pub id: Uuid,
    #[schema(example = "BSCS")]
    pub code: String,
    #[schema(example = "BS Computer Science")]
    pub name: String,
    pub department_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProgramBody {
    /// 1–16 letters, digits and hyphens (upper-cased); `{PROGRAM}` in student IDs.
    #[schema(example = "BSCS")]
    pub code: String,
    #[schema(example = "BS Computer Science")]
    pub name: String,
    /// Omit for an organisation-wide program.
    pub department_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ProgramQuery {
    /// Only programs of this department.
    pub department_id: Option<Uuid>,
}

fn normalise_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Names must be 1–200 characters".into(),
        ));
    }
    Ok(name.to_owned())
}

/// The department a program belongs to.
pub(crate) async fn current_department(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    let department: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT department_id FROM programs WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    department.ok_or_else(|| ApiError::NotFound("No such program".into()))
}

pub(crate) async fn program_resource(
    conn: &mut PgConnection,
    department_id: Option<Uuid>,
) -> Result<Resource, ApiError> {
    accounts::resolve_units(conn, None, department_id).await
}

fn code_conflict(err: sqlx::Error) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A program with this code already exists".into())
        }
        _ => err.into(),
    }
}

/// Programs, ordered by code.
#[utoipa::path(
    get,
    path = "/v1/programs",
    tag = "academics",
    security(("bearer" = [])),
    params(ProgramQuery),
    responses(
        (status = 200, description = "Programs", body = [Program]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_programs(
    access: Access,
    Query(query): Query<ProgramQuery>,
) -> Result<Json<Vec<Program>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let programs = sqlx::query_as(
        "SELECT id, code, name, department_id FROM programs \
         WHERE $1::uuid IS NULL OR department_id = $1 ORDER BY code",
    )
    .bind(query.department_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(programs))
}

#[utoipa::path(
    post,
    path = "/v1/programs",
    tag = "academics",
    security(("bearer" = [])),
    request_body = ProgramBody,
    responses(
        (status = 201, description = "Created", body = Program),
        (status = 403, description = "Missing academics.manage for the department", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails),
        (status = 422, description = "Invalid code, name or department", body = ProblemDetails)
    )
)]
async fn create_program(
    access: Access,
    Json(body): Json<ProgramBody>,
) -> Result<(StatusCode, Json<Program>), ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = program_resource(&mut tx, body.department_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;
    let program = Program {
        id: new_id(),
        code: normalise_code(&body.code)?,
        name: normalise_name(&body.name)?,
        department_id: body.department_id,
    };

    sqlx::query("INSERT INTO programs (id, department_id, code, name) VALUES ($1, $2, $3, $4)")
        .bind(program.id)
        .bind(program.department_id)
        .bind(&program.code)
        .bind(&program.name)
        .execute(&mut *tx)
        .await
        .map_err(code_conflict)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "program.created",
        "program",
        &program.id.to_string(),
        json!({ "code": program.code, "name": program.name, "department_id": program.department_id }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(program)))
}

#[utoipa::path(
    patch,
    path = "/v1/programs/{id}",
    tag = "academics",
    security(("bearer" = [])),
    request_body = ProgramBody,
    params(("id" = Uuid, Path, description = "Program id")),
    responses(
        (status = 200, description = "Updated; existing student IDs keep the old code", body = Program),
        (status = 403, description = "Missing academics.manage where the program is or moves to", body = ProblemDetails),
        (status = 404, description = "No such program", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails)
    )
)]
async fn update_program(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<ProgramBody>,
) -> Result<Json<Program>, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = current_department(&mut tx, id).await?;
    let current = program_resource(&mut tx, current).await?;
    access.require(keys::ACADEMICS_MANAGE, &current)?;
    let moved_to = program_resource(&mut tx, body.department_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &moved_to)?;
    let program = Program {
        id,
        code: normalise_code(&body.code)?,
        name: normalise_name(&body.name)?,
        department_id: body.department_id,
    };

    sqlx::query(
        "UPDATE programs SET department_id = $2, code = $3, name = $4, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(program.department_id)
    .bind(&program.code)
    .bind(&program.name)
    .execute(&mut *tx)
    .await
    .map_err(code_conflict)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "program.updated",
        "program",
        &id.to_string(),
        json!({ "code": program.code, "name": program.name, "department_id": program.department_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(program))
}

#[utoipa::path(
    delete,
    path = "/v1/programs/{id}",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Program id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage", body = ProblemDetails),
        (status = 404, description = "No such program", body = ProblemDetails),
        (status = 409, description = "Students are still admitted to the program", body = ProblemDetails)
    )
)]
async fn delete_program(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = current_department(&mut tx, id).await?;
    let current = program_resource(&mut tx, current).await?;
    access.require(keys::ACADEMICS_MANAGE, &current)?;

    courses::remove_scoped_roles(&mut tx, "program", id).await?;
    sqlx::query("DELETE FROM programs WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
                ApiError::Conflict("Students are still admitted to this program".into())
            }
            _ => err.into(),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "program.deleted",
        "program",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
