//! System health, storage connectivity, and SMTP test endpoints for
//! organisation administrators (especially useful in standalone deployments
//! where there is no separate Provisioner console).

use axum::Json;
use axum::extract::State;
use mlms_config::DeploymentMode;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(system_health))
        .routes(routes!(send_test_email))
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
        return Err(ApiError::Unprocessable("Enter a valid recipient email address".into()));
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
