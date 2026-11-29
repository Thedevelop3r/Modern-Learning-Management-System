//! Roles and permissions (PLAN.md §8).
//!
//! System roles are seeded by migrations and read-only here; admins create
//! custom roles. Nobody can put a permission into a role that they do not
//! hold themselves, so `role.manage` cannot be used to escalate privileges.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{PERMISSIONS, Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;
use crate::audit;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_permissions))
        .routes(routes!(list_roles, create_role))
        .routes(routes!(update_role, delete_role))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Permission {
    #[schema(example = "grade.edit")]
    pub key: String,
    pub group: String,
    pub description: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Role {
    #[schema(example = "teacher")]
    pub key: String,
    pub name: String,
    /// Seeded by the platform; cannot be edited or deleted.
    pub system: bool,
    pub permissions: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RoleBody {
    #[schema(example = "Exam coordinator")]
    pub name: String,
    #[schema(example = json!(["grade.edit", "report.view"]))]
    pub permissions: Vec<String>,
}

/// Every permission a role can contain.
#[utoipa::path(
    get,
    path = "/v1/permissions",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Permission catalogue", body = [Permission]),
        (status = 403, description = "Missing role.view", body = ProblemDetails)
    )
)]
async fn list_permissions(access: Access) -> Result<Json<Vec<Permission>>, ApiError> {
    access.require(keys::ROLE_VIEW, &Resource::ORGANIZATION)?;
    Ok(Json(
        PERMISSIONS
            .iter()
            .map(|info| Permission {
                key: info.key.to_owned(),
                group: info.group.to_owned(),
                description: info.description.to_owned(),
            })
            .collect(),
    ))
}

#[utoipa::path(
    get,
    path = "/v1/roles",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "System roles first, then custom roles", body = [Role]),
        (status = 403, description = "Missing role.view", body = ProblemDetails)
    )
)]
async fn list_roles(access: Access) -> Result<Json<Vec<Role>>, ApiError> {
    access.require(keys::ROLE_VIEW, &Resource::ORGANIZATION)?;
    let rows: Vec<(String, String, bool, Vec<String>)> = sqlx::query_as(
        "SELECT key, name, system, permissions FROM roles ORDER BY system DESC, name",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(key, name, system, permissions)| Role {
                key,
                name,
                system,
                permissions,
            })
            .collect(),
    ))
}

/// Validates a role body against the catalogue and the caller's own grants.
fn validate(access: &Access, body: RoleBody) -> Result<(String, Vec<String>), ApiError> {
    let name = body.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "Role names must be 1–100 characters".into(),
        ));
    }
    let mut permissions = body.permissions;
    permissions.sort();
    permissions.dedup();
    if let Some(unknown) = permissions.iter().find(|p| !mlms_rbac::is_known(p)) {
        return Err(ApiError::Unprocessable(format!(
            "Unknown permission: {unknown}"
        )));
    }
    if permissions
        .iter()
        .any(|p| !mlms_rbac::allows(&access.grants, p, &Resource::ORGANIZATION))
    {
        return Err(ApiError::Forbidden(
            "You can only grant permissions you hold yourself".into(),
        ));
    }
    Ok((name, permissions))
}

/// Role keys are derived from names: `Exam coordinator` → `exam-coordinator`.
fn role_key(name: &str) -> Result<String, ApiError> {
    let mut key = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            key.push(c.to_ascii_lowercase());
        } else if !key.ends_with('-') && !key.is_empty() {
            key.push('-');
        }
    }
    let key = key
        .trim_end_matches('-')
        .chars()
        .take(63)
        .collect::<String>();
    let starts_with_letter = key.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    if key.len() < 2 || !starts_with_letter {
        return Err(ApiError::Unprocessable(
            "Role names must start with a letter and contain at least two letters or digits".into(),
        ));
    }
    Ok(key)
}

#[utoipa::path(
    post,
    path = "/v1/roles",
    tag = "administration",
    security(("bearer" = [])),
    request_body = RoleBody,
    responses(
        (status = 201, description = "Custom role created", body = Role),
        (status = 403, description = "Missing role.manage, or granting a permission you lack", body = ProblemDetails),
        (status = 409, description = "A role with this name exists", body = ProblemDetails),
        (status = 422, description = "Invalid name or unknown permission", body = ProblemDetails)
    )
)]
async fn create_role(
    access: Access,
    Json(body): Json<RoleBody>,
) -> Result<(StatusCode, Json<Role>), ApiError> {
    access.require(keys::ROLE_MANAGE, &Resource::ORGANIZATION)?;
    let (name, permissions) = validate(&access, body)?;
    let role = Role {
        key: role_key(&name)?,
        name,
        system: false,
        permissions,
    };

    let mut tx = access.db().begin().await?;
    sqlx::query("INSERT INTO roles (key, name, permissions) VALUES ($1, $2, $3)")
        .bind(&role.key)
        .bind(&role.name)
        .bind(&role.permissions)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ApiError::Conflict("A role with this name already exists".into())
            }
            _ => err.into(),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "role.created",
        "role",
        &role.key,
        json!({ "name": role.name, "permissions": role.permissions }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(role)))
}

async fn ensure_custom(access: &Access, key: &str) -> Result<(), ApiError> {
    let system: Option<bool> = sqlx::query_scalar("SELECT system FROM roles WHERE key = $1")
        .bind(key)
        .fetch_optional(access.db())
        .await?;
    match system {
        None => Err(ApiError::NotFound("No such role".into())),
        Some(true) => Err(ApiError::Conflict(
            "System roles can't be changed; create a custom role instead".into(),
        )),
        Some(false) => Ok(()),
    }
}

#[utoipa::path(
    patch,
    path = "/v1/roles/{key}",
    tag = "administration",
    security(("bearer" = [])),
    request_body = RoleBody,
    params(("key" = String, Path, description = "Role key")),
    responses(
        (status = 200, description = "Updated; the key stays the same", body = Role),
        (status = 403, description = "Missing role.manage, or granting a permission you lack", body = ProblemDetails),
        (status = 404, description = "No such role", body = ProblemDetails),
        (status = 409, description = "System roles are read-only", body = ProblemDetails)
    )
)]
async fn update_role(
    access: Access,
    Path(key): Path<String>,
    Json(body): Json<RoleBody>,
) -> Result<Json<Role>, ApiError> {
    access.require(keys::ROLE_MANAGE, &Resource::ORGANIZATION)?;
    ensure_custom(&access, &key).await?;
    let (name, permissions) = validate(&access, body)?;

    let mut tx = access.db().begin().await?;
    sqlx::query(
        "UPDATE roles SET name = $2, permissions = $3, updated_at = now() \
         WHERE key = $1 AND NOT system",
    )
    .bind(&key)
    .bind(&name)
    .bind(&permissions)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "role.updated",
        "role",
        &key,
        json!({ "name": name, "permissions": permissions }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(Role {
        key,
        name,
        system: false,
        permissions,
    }))
}

#[utoipa::path(
    delete,
    path = "/v1/roles/{key}",
    tag = "administration",
    security(("bearer" = [])),
    params(("key" = String, Path, description = "Role key")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing role.manage", body = ProblemDetails),
        (status = 404, description = "No such role", body = ProblemDetails),
        (status = 409, description = "System role, or still assigned", body = ProblemDetails)
    )
)]
async fn delete_role(access: Access, Path(key): Path<String>) -> Result<StatusCode, ApiError> {
    access.require(keys::ROLE_MANAGE, &Resource::ORGANIZATION)?;
    ensure_custom(&access, &key).await?;

    let mut tx = access.db().begin().await?;
    sqlx::query("DELETE FROM roles WHERE key = $1 AND NOT system")
        .bind(&key)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
                ApiError::Conflict("This role is still assigned to people".into())
            }
            _ => err.into(),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "role.deleted",
        "role",
        &key,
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
    fn derives_role_keys_from_names() {
        assert_eq!(
            role_key("Exam coordinator").expect("key"),
            "exam-coordinator"
        );
        assert_eq!(
            role_key("  IT / Network  Admin ").expect("key"),
            "it-network-admin"
        );
        assert!(role_key("42 Club").is_err(), "must start with a letter");
        assert!(role_key("!!").is_err());
    }
}
