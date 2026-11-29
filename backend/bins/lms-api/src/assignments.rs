//! Role assignments (PLAN.md §8): a role given to a user at a scope.
//!
//! Assigning or removing a role needs `role.assign` at that scope and every
//! permission the role contains there, so roles can't be used to escalate.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, ScopeType, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts;
use crate::audit;
use crate::authz::Access;
use crate::courses;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_assignments, create_assignment))
        .routes(routes!(delete_assignment))
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct RoleAssignment {
    pub id: Uuid,
    #[schema(example = "teacher")]
    pub role: String,
    #[schema(example = "department")]
    pub scope_type: String,
    pub scope_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AssignmentBody {
    #[schema(example = "teacher")]
    pub role: String,
    /// `organization` (default), `campus`, `department`, `program`, `course`
    /// or `section` (e.g. a teacher of one section).
    pub scope_type: Option<String>,
    /// The campus, department, program, course or section; omitted for the
    /// organisation.
    pub scope_id: Option<Uuid>,
}

/// A scope that doesn't exist is invalid input (and must not look like a
/// missing account).
fn missing_scope(err: ApiError) -> ApiError {
    match err {
        ApiError::NotFound(message) => ApiError::Unprocessable(message),
        other => other,
    }
}

/// An assignment the caller is allowed to make.
pub struct ValidAssignment {
    role: String,
    scope_type: ScopeType,
    scope_id: Option<Uuid>,
}

impl ValidAssignment {
    /// An organisation-wide role given automatically with an account
    /// (`student`, `guardian`). Only for system roles without permissions,
    /// so no escalation check applies.
    pub(crate) fn system(role: &str) -> Self {
        Self {
            role: role.to_owned(),
            scope_type: ScopeType::Organization,
            scope_id: None,
        }
    }
}

pub async fn check_assignable(
    access: &Access,
    conn: &mut PgConnection,
    body: &AssignmentBody,
) -> Result<ValidAssignment, ApiError> {
    let scope_type = match body.scope_type.as_deref() {
        None => ScopeType::Organization,
        Some(value) => ScopeType::parse(value)
            .ok_or_else(|| ApiError::Unprocessable(format!("Unknown scope type: {value}")))?,
    };
    check(access, conn, &body.role, scope_type, body.scope_id).await
}

async fn check(
    access: &Access,
    conn: &mut PgConnection,
    role: &str,
    scope_type: ScopeType,
    scope_id: Option<Uuid>,
) -> Result<ValidAssignment, ApiError> {
    let resource = match (scope_type, scope_id) {
        (ScopeType::Organization, None) => Resource::ORGANIZATION,
        (ScopeType::Organization, Some(_)) => {
            return Err(ApiError::Unprocessable(
                "Organisation-wide roles have no scope_id".into(),
            ));
        }
        (ScopeType::Campus, Some(id)) => {
            accounts::resolve_units(&mut *conn, Some(id), None).await?
        }
        (ScopeType::Department, Some(id)) => {
            accounts::resolve_units(&mut *conn, None, Some(id)).await?
        }
        (ScopeType::Program, Some(id)) => courses::program_resource(&mut *conn, id)
            .await
            .map_err(missing_scope)?,
        (ScopeType::Course, Some(id)) => courses::course_resource(&mut *conn, id)
            .await
            .map_err(missing_scope)?,
        (ScopeType::Section, Some(id)) => courses::section_resource(&mut *conn, id)
            .await
            .map_err(missing_scope)?,
        (_, None) => {
            return Err(ApiError::Unprocessable(format!(
                "{} roles need a scope_id",
                scope_type.as_str()
            )));
        }
    };
    access.require(keys::ROLE_ASSIGN, &resource)?;

    let permissions: Option<Vec<String>> =
        sqlx::query_scalar("SELECT permissions FROM roles WHERE key = $1")
            .bind(role)
            .fetch_optional(&mut *conn)
            .await?;
    let permissions =
        permissions.ok_or_else(|| ApiError::Unprocessable(format!("No such role: {role}")))?;
    if permissions
        .iter()
        .any(|permission| !mlms_rbac::allows(&access.grants, permission, &resource))
    {
        return Err(ApiError::Forbidden(
            "You can only assign roles whose permissions you hold".into(),
        ));
    }
    Ok(ValidAssignment {
        role: role.to_owned(),
        scope_type,
        scope_id,
    })
}

pub async fn insert(
    conn: &mut PgConnection,
    user_id: Uuid,
    assignment: &ValidAssignment,
) -> Result<RoleAssignment, ApiError> {
    let row = RoleAssignment {
        id: new_id(),
        role: assignment.role.clone(),
        scope_type: assignment.scope_type.as_str().to_owned(),
        scope_id: assignment.scope_id,
    };
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role, scope_type, scope_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(row.id)
    .bind(user_id)
    .bind(&row.role)
    .bind(&row.scope_type)
    .bind(row.scope_id)
    .execute(&mut *conn)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("This person already has this role there".into())
        }
        _ => err.into(),
    })?;
    Ok(row)
}

#[utoipa::path(
    get,
    path = "/v1/users/{id}/roles",
    tag = "people",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 200, description = "Role assignments", body = [RoleAssignment]),
        (status = 403, description = "Missing user.view there", body = ProblemDetails),
        (status = 404, description = "No such account", body = ProblemDetails)
    )
)]
async fn list_assignments(
    access: Access,
    Path(user_id): Path<Uuid>,
) -> Result<Json<Vec<RoleAssignment>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = accounts::account_resource(&mut conn, user_id).await?;
    access.require(keys::USER_VIEW, &resource)?;
    let rows: Vec<RoleAssignment> = sqlx::query_as(
        "SELECT id, role, scope_type, scope_id FROM role_assignments \
         WHERE user_id = $1 ORDER BY created_at, id",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/v1/users/{id}/roles",
    tag = "people",
    security(("bearer" = [])),
    request_body = AssignmentBody,
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 201, description = "Assigned", body = RoleAssignment),
        (status = 403, description = "Missing role.assign there, or the role has permissions you lack", body = ProblemDetails),
        (status = 404, description = "No such account", body = ProblemDetails),
        (status = 409, description = "Already assigned", body = ProblemDetails),
        (status = 422, description = "Unknown role or scope", body = ProblemDetails)
    )
)]
async fn create_assignment(
    access: Access,
    Path(user_id): Path<Uuid>,
    Json(body): Json<AssignmentBody>,
) -> Result<(StatusCode, Json<RoleAssignment>), ApiError> {
    let mut tx = access.db().begin().await?;
    accounts::account_resource(&mut tx, user_id).await?;
    let valid = check_assignable(&access, &mut tx, &body).await?;
    let row = insert(&mut tx, user_id, &valid).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "role.assigned",
        "user",
        &user_id.to_string(),
        json!({
            "assignment_id": row.id,
            "role": row.role,
            "scope_type": row.scope_type,
            "scope_id": row.scope_id,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    delete,
    path = "/v1/users/{id}/roles/{assignment_id}",
    tag = "people",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "User id"),
        ("assignment_id" = Uuid, Path, description = "Role assignment id")
    ),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing role.assign there, or the role has permissions you lack", body = ProblemDetails),
        (status = 404, description = "No such role assignment", body = ProblemDetails),
        (status = 409, description = "The organisation's last owner", body = ProblemDetails)
    )
)]
async fn delete_assignment(
    access: Access,
    Path((user_id, assignment_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let row: Option<RoleAssignment> = sqlx::query_as(
        "SELECT id, role, scope_type, scope_id FROM role_assignments \
         WHERE id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(assignment_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let row = row.ok_or_else(|| ApiError::NotFound("No such role assignment".into()))?;
    let scope_type = ScopeType::parse(&row.scope_type).ok_or_else(|| {
        ApiError::Internal(anyhow::anyhow!("unknown scope type {}", row.scope_type))
    })?;
    check(&access, &mut tx, &row.role, scope_type, row.scope_id).await?;

    if row.role == "owner" {
        // Locks the other owners' rows so two owners can't remove each other at once.
        let other_owners: Vec<Uuid> = sqlx::query_scalar(
            "SELECT ra.id FROM role_assignments ra JOIN users u ON u.id = ra.user_id \
             WHERE ra.role = 'owner' AND u.status = 'active' AND ra.user_id <> $1 \
             FOR UPDATE OF ra",
        )
        .bind(user_id)
        .fetch_all(&mut *tx)
        .await?;
        if other_owners.is_empty() {
            return Err(ApiError::Conflict(
                "An organisation needs at least one active owner".into(),
            ));
        }
    }

    sqlx::query("DELETE FROM role_assignments WHERE id = $1")
        .bind(assignment_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "role.unassigned",
        "user",
        &user_id.to_string(),
        json!({
            "assignment_id": row.id,
            "role": row.role,
            "scope_type": row.scope_type,
            "scope_id": row.scope_id,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
