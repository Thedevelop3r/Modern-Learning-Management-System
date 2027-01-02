//! SCORM course package import and LTI 1.3 external tool interoperability.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;

const UPLOAD_URL_TTL: Duration = Duration::from_secs(900);

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_lti_tools, create_lti_tool))
        .routes(routes!(delete_lti_tool))
        .routes(routes!(launch_lti_tool))
        .routes(routes!(list_course_scorm, create_course_scorm))
        .routes(routes!(delete_course_scorm))
}

fn validate_http_url(value: &str, field: &str) -> Result<String, ApiError> {
    let trimmed = value.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) || trimmed.len() > 2048
    {
        return Err(ApiError::Unprocessable(format!(
            "{field} must be a valid http(s) URL"
        )));
    }
    Ok(trimmed.to_owned())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LtiTool {
    pub id: Uuid,
    pub name: String,
    pub client_id: String,
    pub oidc_login_url: String,
    pub launch_url: String,
    pub jwks_url: Option<String>,
    pub deployment_id: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateLtiToolBody {
    pub name: String,
    pub client_id: String,
    pub oidc_login_url: String,
    pub launch_url: String,
    pub jwks_url: Option<String>,
    pub deployment_id: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LtiLaunchPayload {
    pub oidc_login_url: String,
    pub target_link_uri: String,
    pub client_id: String,
    pub lti_deployment_id: String,
    pub login_hint: String,
    pub lti_message_hint: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ScormPackage {
    pub id: Uuid,
    pub course_id: Uuid,
    pub title: String,
    pub version: String,
    pub storage_key: String,
    pub launch_path: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateScormBody {
    pub title: String,
    pub version: Option<String>,
    pub launch_path: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreateScormResponse {
    pub package: ScormPackage,
    pub upload_url: String,
}

#[utoipa::path(
    get,
    path = "/v1/lti/tools",
    tag = "interoperability",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Configured LTI 1.3 external tools", body = [LtiTool])
    )
)]
async fn list_lti_tools(access: Access) -> Result<Json<Vec<LtiTool>>, ApiError> {
    let is_admin = access.allows(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION);
    let sql = if is_admin {
        "SELECT id, name, client_id, oidc_login_url, launch_url, jwks_url, deployment_id, enabled, \
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM lti_tools ORDER BY created_at DESC"
    } else {
        "SELECT id, name, client_id, oidc_login_url, launch_url, jwks_url, deployment_id, enabled, \
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM lti_tools WHERE enabled = true ORDER BY name"
    };
    let rows: Vec<LtiTool> = sqlx::query_as(sql).fetch_all(access.db()).await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/v1/lti/tools",
    tag = "interoperability",
    security(("bearer" = [])),
    request_body = CreateLtiToolBody,
    responses(
        (status = 201, description = "LTI 1.3 tool registered", body = LtiTool),
        (status = 403, description = "Missing org.manage", body = ProblemDetails),
        (status = 422, description = "Invalid tool fields", body = ProblemDetails)
    )
)]
async fn create_lti_tool(
    access: Access,
    Json(body): Json<CreateLtiToolBody>,
) -> Result<(StatusCode, Json<LtiTool>), ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(ApiError::Unprocessable("name must be 1–120 characters".into()));
    }
    let client_id = body.client_id.trim();
    if client_id.is_empty() || client_id.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "client_id must be 1–200 characters".into(),
        ));
    }
    let oidc_login_url = validate_http_url(&body.oidc_login_url, "oidc_login_url")?;
    let launch_url = validate_http_url(&body.launch_url, "launch_url")?;
    let jwks_url = match body.jwks_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(url) => Some(validate_http_url(url, "jwks_url")?),
        None => None,
    };

    let id = new_id();
    let deployment_id = body
        .deployment_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("dep-{}", &id.simple().to_string()[..8]));
    let enabled = body.enabled.unwrap_or(true);

    let mut tx = access.db().begin().await?;
    let row: LtiTool = sqlx::query_as(
        "INSERT INTO lti_tools \
            (id, name, client_id, oidc_login_url, launch_url, jwks_url, deployment_id, enabled) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         RETURNING id, name, client_id, oidc_login_url, launch_url, jwks_url, deployment_id, enabled, \
                   to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at",
    )
    .bind(id)
    .bind(name)
    .bind(client_id)
    .bind(&oidc_login_url)
    .bind(&launch_url)
    .bind(&jwks_url)
    .bind(&deployment_id)
    .bind(enabled)
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "lti.tool.created",
        "lti_tool",
        &id.to_string(),
        json!({ "name": row.name, "client_id": row.client_id }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    delete,
    path = "/v1/lti/tools/{id}",
    tag = "interoperability",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "LTI tool id")),
    responses(
        (status = 204, description = "LTI tool deleted"),
        (status = 403, description = "Missing org.manage", body = ProblemDetails),
        (status = 404, description = "LTI tool not found", body = ProblemDetails)
    )
)]
async fn delete_lti_tool(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let res = sqlx::query("DELETE FROM lti_tools WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::NotFound("LTI tool not found".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "lti.tool.deleted",
        "lti_tool",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/lti/tools/{id}/launch",
    tag = "interoperability",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "LTI tool id")),
    responses(
        (status = 200, description = "LTI 1.3 OIDC initiation parameters", body = LtiLaunchPayload),
        (status = 404, description = "LTI tool not found or disabled", body = ProblemDetails)
    )
)]
async fn launch_lti_tool(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<LtiLaunchPayload>, ApiError> {
    let tool: Option<LtiTool> = sqlx::query_as(
        "SELECT id, name, client_id, oidc_login_url, launch_url, jwks_url, deployment_id, enabled, \
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM lti_tools WHERE id = $1 AND enabled = true",
    )
    .bind(id)
    .fetch_optional(access.db())
    .await?;
    let Some(tool) = tool else {
        return Err(ApiError::NotFound("LTI tool not found or disabled".into()));
    };

    let tenant_id = access.user.tenant.record.context.tenant_id.as_uuid();
    Ok(Json(LtiLaunchPayload {
        oidc_login_url: tool.oidc_login_url,
        target_link_uri: tool.launch_url,
        client_id: tool.client_id,
        lti_deployment_id: tool.deployment_id,
        login_hint: access.user_id().to_string(),
        lti_message_hint: format!("{tenant_id}:{id}"),
    }))
}

#[utoipa::path(
    get,
    path = "/v1/courses/{id}/scorm",
    tag = "interoperability",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Course id")),
    responses(
        (status = 200, description = "SCORM packages attached to course", body = [ScormPackage])
    )
)]
async fn list_course_scorm(
    access: Access,
    Path(course_id): Path<Uuid>,
) -> Result<Json<Vec<ScormPackage>>, ApiError> {
    let rows: Vec<ScormPackage> = sqlx::query_as(
        "SELECT id, course_id, title, version, storage_key, launch_path, \
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM scorm_packages WHERE course_id = $1 ORDER BY created_at DESC",
    )
    .bind(course_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/v1/courses/{id}/scorm",
    tag = "interoperability",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Course id")),
    request_body = CreateScormBody,
    responses(
        (status = 201, description = "SCORM package registered with presigned zip upload URL", body = CreateScormResponse),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 404, description = "Course not found", body = ProblemDetails),
        (status = 422, description = "Invalid SCORM metadata", body = ProblemDetails)
    )
)]
async fn create_course_scorm(
    State(state): State<AppState>,
    access: Access,
    Path(course_id): Path<Uuid>,
    Json(body): Json<CreateScormBody>,
) -> Result<(StatusCode, Json<CreateScormResponse>), ApiError> {
    access.require(keys::ORG_STRUCTURE_MANAGE, &Resource::ORGANIZATION)?;
    let title = body.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable("title must be 1–200 characters".into()));
    }
    let version = body
        .version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("1.2");
    if version != "1.2" && version != "2004" {
        return Err(ApiError::Unprocessable(
            "version must be '1.2' or '2004'".into(),
        ));
    }
    let launch_path = body
        .launch_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("index.html");

    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM courses WHERE id = $1)")
        .bind(course_id)
        .fetch_one(access.db())
        .await?;
    if !exists {
        return Err(ApiError::NotFound("Course not found".into()));
    }

    let id = new_id();
    let storage_key = format!("scorm/{course_id}/{id}.zip");
    let bucket = mlms_storage::tenant_bucket_name(
        &state.object_storage.bucket_prefix,
        access.user.tenant.record.context.tenant_id,
    );
    let upload_url = mlms_storage::presign_upload(
        &state.storage,
        &bucket,
        &storage_key,
        "application/zip",
        UPLOAD_URL_TTL,
    )
    .await
    .map_err(ApiError::from)?;

    let mut tx = access.db().begin().await?;
    let package: ScormPackage = sqlx::query_as(
        "INSERT INTO scorm_packages (id, course_id, title, version, storage_key, launch_path, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         RETURNING id, course_id, title, version, storage_key, launch_path, \
                   to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at",
    )
    .bind(id)
    .bind(course_id)
    .bind(title)
    .bind(version)
    .bind(&storage_key)
    .bind(launch_path)
    .bind(access.user_id())
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "scorm.package.created",
        "scorm_package",
        &id.to_string(),
        json!({ "course_id": course_id, "version": version }),
    )
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateScormResponse {
            package,
            upload_url,
        }),
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/courses/{course_id}/scorm/{package_id}",
    tag = "interoperability",
    security(("bearer" = [])),
    params(
        ("course_id" = Uuid, Path, description = "Course id"),
        ("package_id" = Uuid, Path, description = "SCORM package id")
    ),
    responses(
        (status = 204, description = "SCORM package deleted"),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 404, description = "SCORM package not found", body = ProblemDetails)
    )
)]
async fn delete_course_scorm(
    State(state): State<AppState>,
    access: Access,
    Path((course_id, package_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    access.require(keys::ORG_STRUCTURE_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let storage_key: Option<String> = sqlx::query_scalar(
        "DELETE FROM scorm_packages WHERE id = $1 AND course_id = $2 RETURNING storage_key",
    )
    .bind(package_id)
    .bind(course_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(storage_key) = storage_key else {
        return Err(ApiError::NotFound("SCORM package not found".into()));
    };
    tx.commit().await?;

    let bucket = mlms_storage::tenant_bucket_name(
        &state.object_storage.bucket_prefix,
        access.user.tenant.record.context.tenant_id,
    );
    let _ = mlms_storage::delete_object(&state.storage, &bucket, &storage_key).await;
    Ok(StatusCode::NO_CONTENT)
}
