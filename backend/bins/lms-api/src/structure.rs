//! Organisation structure: campuses and departments (PLAN.md §6).

use axum::Json;
use axum::extract::{Path, Query};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_campuses, create_campus))
        .routes(routes!(update_campus, delete_campus))
        .routes(routes!(list_departments, create_department))
        .routes(routes!(update_department, delete_department))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CampusBody {
    /// Short code used in IDs, e.g. `MAIN` or `LHR`. Upper-cased.
    #[schema(example = "MAIN")]
    pub code: String,
    #[schema(example = "Main Campus")]
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Campus {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DepartmentBody {
    #[schema(example = "SCI")]
    pub code: String,
    #[schema(example = "Science")]
    pub name: String,
    /// Omit for an organisation-wide department.
    pub campus_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Department {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub campus_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DepartmentQuery {
    /// Only departments of this campus.
    pub campus_id: Option<Uuid>,
}

/// Codes appear in generated IDs: 1–16 upper-case letters, digits and hyphens.
pub(crate) fn normalise_code(code: &str) -> Result<String, ApiError> {
    let code = code.trim().to_ascii_uppercase();
    let valid = !code.is_empty()
        && code.len() <= 16
        && !code.starts_with('-')
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-');
    if valid {
        Ok(code)
    } else {
        Err(ApiError::Unprocessable(
            "Codes use 1–16 letters, digits and hyphens".into(),
        ))
    }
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

fn conflict_or(err: sqlx::Error, conflict: &str) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict(conflict.to_owned())
        }
        _ => err.into(),
    }
}

/// Campuses, ordered by code.
#[utoipa::path(
    get,
    path = "/v1/campuses",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Campuses", body = [Campus]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_campuses(access: Access) -> Result<Json<Vec<Campus>>, ApiError> {
    access.require(keys::ORG_STRUCTURE_VIEW, &Resource::ORGANIZATION)?;
    let rows: Vec<(Uuid, String, String)> =
        sqlx::query_as("SELECT id, code, name FROM campuses ORDER BY code")
            .fetch_all(access.db())
            .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, code, name)| Campus { id, code, name })
            .collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/campuses",
    tag = "administration",
    security(("bearer" = [])),
    request_body = CampusBody,
    responses(
        (status = 201, description = "Created", body = Campus),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails),
        (status = 422, description = "Invalid code or name", body = ProblemDetails)
    )
)]
async fn create_campus(
    access: Access,
    Json(body): Json<CampusBody>,
) -> Result<(StatusCode, Json<Campus>), ApiError> {
    access.require(keys::ORG_STRUCTURE_MANAGE, &Resource::ORGANIZATION)?;
    let campus = Campus {
        id: new_id(),
        code: normalise_code(&body.code)?,
        name: normalise_name(&body.name)?,
    };

    let mut tx = access.db().begin().await?;
    sqlx::query("INSERT INTO campuses (id, code, name) VALUES ($1, $2, $3)")
        .bind(campus.id)
        .bind(&campus.code)
        .bind(&campus.name)
        .execute(&mut *tx)
        .await
        .map_err(|err| conflict_or(err, "A campus with this code already exists"))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "campus.created",
        "campus",
        &campus.id.to_string(),
        json!({ "code": campus.code, "name": campus.name }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(campus)))
}

#[utoipa::path(
    patch,
    path = "/v1/campuses/{id}",
    tag = "administration",
    security(("bearer" = [])),
    request_body = CampusBody,
    params(("id" = Uuid, Path, description = "Campus id")),
    responses(
        (status = 200, description = "Updated", body = Campus),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 404, description = "No such campus", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails)
    )
)]
async fn update_campus(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<CampusBody>,
) -> Result<Json<Campus>, ApiError> {
    access.require(keys::ORG_STRUCTURE_MANAGE, &Resource::unit(Some(id), None))?;
    let campus = Campus {
        id,
        code: normalise_code(&body.code)?,
        name: normalise_name(&body.name)?,
    };

    let mut tx = access.db().begin().await?;
    let updated =
        sqlx::query("UPDATE campuses SET code = $2, name = $3, updated_at = now() WHERE id = $1")
            .bind(id)
            .bind(&campus.code)
            .bind(&campus.name)
            .execute(&mut *tx)
            .await
            .map_err(|err| conflict_or(err, "A campus with this code already exists"))?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such campus".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "campus.updated",
        "campus",
        &id.to_string(),
        json!({ "code": campus.code, "name": campus.name }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(campus))
}

#[utoipa::path(
    delete,
    path = "/v1/campuses/{id}",
    tag = "administration",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Campus id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 404, description = "No such campus", body = ProblemDetails),
        (status = 409, description = "The campus still has departments", body = ProblemDetails)
    )
)]
async fn delete_campus(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ORG_STRUCTURE_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let deleted = sqlx::query("DELETE FROM campuses WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => ApiError::Conflict(
                "Move or delete this campus's departments, staff and students first".into(),
            ),
            _ => err.into(),
        })?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such campus".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "campus.deleted",
        "campus",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Departments, ordered by code.
#[utoipa::path(
    get,
    path = "/v1/departments",
    tag = "administration",
    security(("bearer" = [])),
    params(DepartmentQuery),
    responses(
        (status = 200, description = "Departments", body = [Department]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_departments(
    access: Access,
    Query(query): Query<DepartmentQuery>,
) -> Result<Json<Vec<Department>>, ApiError> {
    access.require(keys::ORG_STRUCTURE_VIEW, &Resource::ORGANIZATION)?;
    let rows: Vec<(Uuid, String, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, code, name, campus_id FROM departments \
         WHERE $1::uuid IS NULL OR campus_id = $1 ORDER BY code",
    )
    .bind(query.campus_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, code, name, campus_id)| Department {
                id,
                code,
                name,
                campus_id,
            })
            .collect(),
    ))
}

fn department_error(err: sqlx::Error) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            ApiError::Unprocessable("No such campus".into())
        }
        _ => conflict_or(err, "A department with this code already exists"),
    }
}

#[utoipa::path(
    post,
    path = "/v1/departments",
    tag = "administration",
    security(("bearer" = [])),
    request_body = DepartmentBody,
    responses(
        (status = 201, description = "Created", body = Department),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails),
        (status = 422, description = "Invalid code, name or campus", body = ProblemDetails)
    )
)]
async fn create_department(
    access: Access,
    Json(body): Json<DepartmentBody>,
) -> Result<(StatusCode, Json<Department>), ApiError> {
    access.require(
        keys::ORG_STRUCTURE_MANAGE,
        &Resource::unit(body.campus_id, None),
    )?;
    let department = Department {
        id: new_id(),
        code: normalise_code(&body.code)?,
        name: normalise_name(&body.name)?,
        campus_id: body.campus_id,
    };

    let mut tx = access.db().begin().await?;
    sqlx::query("INSERT INTO departments (id, campus_id, code, name) VALUES ($1, $2, $3, $4)")
        .bind(department.id)
        .bind(department.campus_id)
        .bind(&department.code)
        .bind(&department.name)
        .execute(&mut *tx)
        .await
        .map_err(department_error)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "department.created",
        "department",
        &department.id.to_string(),
        json!({ "code": department.code, "name": department.name, "campus_id": department.campus_id }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(department)))
}

#[utoipa::path(
    patch,
    path = "/v1/departments/{id}",
    tag = "administration",
    security(("bearer" = [])),
    request_body = DepartmentBody,
    params(("id" = Uuid, Path, description = "Department id")),
    responses(
        (status = 200, description = "Updated", body = Department),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 404, description = "No such department", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails)
    )
)]
async fn update_department(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<DepartmentBody>,
) -> Result<Json<Department>, ApiError> {
    let current: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT campus_id FROM departments WHERE id = $1")
            .bind(id)
            .fetch_optional(access.db())
            .await?;
    let Some(current_campus) = current else {
        return Err(ApiError::NotFound("No such department".into()));
    };
    // Needs the permission where the department is now and where it moves to.
    access.require(
        keys::ORG_STRUCTURE_MANAGE,
        &Resource::unit(current_campus, Some(id)),
    )?;
    access.require(
        keys::ORG_STRUCTURE_MANAGE,
        &Resource::unit(body.campus_id, Some(id)),
    )?;
    let department = Department {
        id,
        code: normalise_code(&body.code)?,
        name: normalise_name(&body.name)?,
        campus_id: body.campus_id,
    };

    let mut tx = access.db().begin().await?;
    sqlx::query(
        "UPDATE departments SET code = $2, name = $3, campus_id = $4, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&department.code)
    .bind(&department.name)
    .bind(department.campus_id)
    .execute(&mut *tx)
    .await
    .map_err(department_error)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "department.updated",
        "department",
        &id.to_string(),
        json!({ "code": department.code, "name": department.name, "campus_id": department.campus_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(department))
}

#[utoipa::path(
    delete,
    path = "/v1/departments/{id}",
    tag = "administration",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Department id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 404, description = "No such department", body = ProblemDetails),
        (status = 409, description = "Staff still belong to the department", body = ProblemDetails)
    )
)]
async fn delete_department(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let current: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT campus_id FROM departments WHERE id = $1")
            .bind(id)
            .fetch_optional(access.db())
            .await?;
    let Some(campus) = current else {
        return Err(ApiError::NotFound("No such department".into()));
    };
    access.require(
        keys::ORG_STRUCTURE_MANAGE,
        &Resource::unit(campus, Some(id)),
    )?;

    let mut tx = access.db().begin().await?;
    sqlx::query("DELETE FROM departments WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => ApiError::Conflict(
                "Move this department's programs, staff and students first".into(),
            ),
            _ => err.into(),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "department.deleted",
        "department",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_upper_cased_and_validated() {
        assert_eq!(normalise_code(" lhr-1 ").expect("valid"), "LHR-1");
        for invalid in ["", "-A", "WITH SPACE", "TOO-LONG-CODE-1234", "ÜBER"] {
            assert!(normalise_code(invalid).is_err(), "{invalid}");
        }
        assert!(normalise_name("   ").is_err());
        assert_eq!(
            normalise_name("  Main Campus ").expect("valid"),
            "Main Campus"
        );
    }
}
