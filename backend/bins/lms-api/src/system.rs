//! System health, storage connectivity, and SMTP test endpoints for
//! organisation administrators (especially useful in standalone deployments
//! where there is no separate Provisioner console).

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use mlms_config::DeploymentMode;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use mlms_rbac::{Resource, keys};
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
        .routes(routes!(system_health))
        .routes(routes!(send_test_email))
        .routes(routes!(get_retention_settings, update_retention_settings))
        .routes(routes!(export_organization_data))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SystemHealth {
    pub version: String,
    pub deployment_mode: String,
    pub database_ok: bool,
    pub storage_ok: bool,
    pub events_connected: bool,
    pub bucket_name: String,
    pub users_count: i64,
    pub courses_count: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestEmailRequest {
    pub to: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TestEmailResponse {
    pub sent_to: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct RetentionSettings {
    /// Days to keep live-class recordings (0 = keep forever).
    pub recordings_days: i32,
    /// Days to keep chat messages (0 = keep forever).
    pub chat_messages_days: i32,
    /// Days to keep audit log entries (0 = keep forever).
    pub audit_log_days: i32,
}

#[utoipa::path(
    get,
    path = "/v1/system/health",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Instance health and resource counts", body = SystemHealth),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn system_health(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<SystemHealth>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;

    let database_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(access.db())
        .await
        .is_ok();
    let bucket_name = crate::storage::bucket_name(&state, &access);
    let storage_ok = state.storage.head_bucket_req(&bucket_name).await.is_ok();

    let users_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(access.db())
        .await
        .unwrap_or(0);
    let courses_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses")
        .fetch_one(access.db())
        .await
        .unwrap_or(0);

    let deployment_mode = match state.deployment_mode {
        DeploymentMode::Standalone => "standalone",
        DeploymentMode::MultiTenant => "multi_tenant",
    };

    Ok(Json(SystemHealth {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        deployment_mode: deployment_mode.to_owned(),
        database_ok,
        storage_ok,
        events_connected: state.events.is_some(),
        bucket_name,
        users_count,
        courses_count,
    }))
}

#[utoipa::path(
    post,
    path = "/v1/system/test-email",
    tag = "administration",
    security(("bearer" = [])),
    request_body = TestEmailRequest,
    responses(
        (status = 200, description = "Test email dispatched", body = TestEmailResponse),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid recipient address", body = ProblemDetails)
    )
)]
async fn send_test_email(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<TestEmailRequest>,
) -> Result<Json<TestEmailResponse>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let to = body.to.trim().to_owned();
    if !to.contains('@') || to.len() < 5 {
        return Err(ApiError::Unprocessable(
            "Enter a valid recipient email address".into(),
        ));
    }

    let tenant_id = access.user.tenant.record.context.tenant_id.as_uuid();
    let from = crate::mail_sender::sending_address(&state.control, tenant_id).await;
    let org_name = &access.user.tenant.record.name;
    let message = Email {
        to: to.clone(),
        subject: format!("{org_name} — SMTP test email"),
        text: format!(
            "This is a test email from {org_name} running Modern LMS v{}. Your outgoing email configuration is working.",
            env!("CARGO_PKG_VERSION")
        ),
    };
    state
        .mailer
        .send_as(message, from.as_deref())
        .await
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("sending test email failed: {err}")))?;

    Ok(Json(TestEmailResponse { sent_to: to }))
}

#[utoipa::path(
    get,
    path = "/v1/system/retention",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Current data retention settings", body = RetentionSettings),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn get_retention_settings(access: Access) -> Result<Json<RetentionSettings>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let settings: RetentionSettings = sqlx::query_as(
        "SELECT recordings_days, chat_messages_days, audit_log_days \
         FROM retention_settings WHERE singleton",
    )
    .fetch_one(access.db())
    .await?;
    Ok(Json(settings))
}

#[utoipa::path(
    put,
    path = "/v1/system/retention",
    tag = "administration",
    security(("bearer" = [])),
    request_body = RetentionSettings,
    responses(
        (status = 200, description = "Updated data retention settings", body = RetentionSettings),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid retention days", body = ProblemDetails)
    )
)]
async fn update_retention_settings(
    access: Access,
    Json(body): Json<RetentionSettings>,
) -> Result<Json<RetentionSettings>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    for (field, val) in [
        ("recordings_days", body.recordings_days),
        ("chat_messages_days", body.chat_messages_days),
        ("audit_log_days", body.audit_log_days),
    ] {
        if !(0..=3650).contains(&val) {
            return Err(ApiError::Unprocessable(format!(
                "{field} must be between 0 (keep forever) and 3650 days"
            )));
        }
    }

    let mut tx = access.db().begin().await?;
    sqlx::query(
        "UPDATE retention_settings \
         SET recordings_days = $1, chat_messages_days = $2, audit_log_days = $3, updated_at = now() \
         WHERE singleton",
    )
    .bind(body.recordings_days)
    .bind(body.chat_messages_days)
    .bind(body.audit_log_days)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "system.retention_updated",
        "organization",
        &access.user.tenant.record.context.slug,
        json!({
            "recordings_days": body.recordings_days,
            "chat_messages_days": body.chat_messages_days,
            "audit_log_days": body.audit_log_days,
        }),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(body))
}

#[utoipa::path(
    get,
    path = "/v1/system/export",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "JSON export bundle for the organisation", content_type = "application/json"),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn export_organization_data(access: Access) -> Result<Response, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;

    let users: Vec<(uuid::Uuid, String, String, String)> = sqlx::query_as(
        "SELECT id, email, display_name, status FROM users ORDER BY created_at ASC",
    )
    .fetch_all(access.db())
    .await?;

    let courses: Vec<(uuid::Uuid, String, String)> =
        sqlx::query_as("SELECT id, code, title FROM courses ORDER BY code ASC")
            .fetch_all(access.db())
            .await?;

    let retention: RetentionSettings = sqlx::query_as(
        "SELECT recordings_days, chat_messages_days, audit_log_days \
         FROM retention_settings WHERE singleton",
    )
    .fetch_one(access.db())
    .await?;

    let mut tx = access.db().begin().await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "system.data_exported",
        "organization",
        &access.user.tenant.record.context.slug,
        json!({ "users": users.len(), "courses": courses.len() }),
    )
    .await?;
    tx.commit().await?;

    let payload = json!({
        "organization": {
            "id": access.user.tenant.record.context.tenant_id.as_uuid(),
            "slug": access.user.tenant.record.context.slug,
            "name": access.user.tenant.record.name,
            "kind": access.user.tenant.record.kind,
            "default_locale": access.user.tenant.record.default_locale,
        },
        "retention": retention,
        "users": users.into_iter().map(|(id, email, display_name, status)| json!({
            "id": id,
            "email": email,
            "display_name": display_name,
            "status": status,
        })).collect::<Vec<_>>(),
        "courses": courses.into_iter().map(|(id, code, title)| json!({
            "id": id,
            "code": code,
            "title": title,
        })).collect::<Vec<_>>(),
    });

    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|err| ApiError::Internal(err.into()))?;

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"organization-export.json\"",
            ),
        ],
        bytes,
    )
        .into_response())
}
