//! Push notification device registration (PLAN.md §6's "in-app + email +
//! push" announcements bullet).
//!
//! This module owns only the device registry endpoints. Delivery itself —
//! recording an in-app notification and pushing to every registered
//! device — lives in `mlms_notify::notify`, shared with `bins/workers`;
//! see `mlms_push`'s own doc comment for what has and hasn't been
//! exercised against a real FCM/APNs provider.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;
use crate::authz::Access;

const PLATFORMS: &[&str] = &["ios", "android", "web"];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(register_device))
        .routes(routes!(unregister_device))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RegisterDeviceBody {
    /// `ios`, `android` or `web`.
    #[schema(example = "android")]
    pub platform: String,
    /// The FCM/APNs/web-push token, opaque to this API.
    pub token: String,
}

/// Registers (or re-registers) a device for push notifications. Registering
/// a token already owned by another account repoints it here — a device
/// only ever wants its newest owner to receive its pushes.
#[utoipa::path(
    post,
    path = "/v1/me/devices",
    tag = "dashboard",
    security(("bearer" = [])),
    request_body = RegisterDeviceBody,
    responses(
        (status = 204, description = "Registered"),
        (status = 422, description = "Invalid platform or token", body = ProblemDetails)
    )
)]
async fn register_device(
    access: Access,
    Json(body): Json<RegisterDeviceBody>,
) -> Result<StatusCode, ApiError> {
    let token = body.token.trim();
    if token.is_empty() || token.chars().count() > 4096 {
        return Err(ApiError::Unprocessable("Invalid device token".into()));
    }
    if !PLATFORMS.contains(&body.platform.as_str()) {
        return Err(ApiError::Unprocessable(format!(
            "platform must be one of: {}",
            PLATFORMS.join(", ")
        )));
    }
    sqlx::query(
        "INSERT INTO device_registrations (id, user_id, platform, token) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (token) DO UPDATE SET user_id = $2, platform = $3",
    )
    .bind(new_id())
    .bind(access.user_id())
    .bind(&body.platform)
    .bind(token)
    .execute(access.db())
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Unregisters a device (sign-out, or the user turning notifications off).
/// A no-op if it's not registered, or registered to someone else.
#[utoipa::path(
    delete,
    path = "/v1/me/devices/{token}",
    tag = "dashboard",
    security(("bearer" = [])),
    params(("token" = String, Path, description = "The token passed to registration")),
    responses((status = 204, description = "Unregistered"))
)]
async fn unregister_device(
    access: Access,
    Path(token): Path<String>,
) -> Result<StatusCode, ApiError> {
    sqlx::query("DELETE FROM device_registrations WHERE token = $1 AND user_id = $2")
        .bind(token)
        .bind(access.user_id())
        .execute(access.db())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
