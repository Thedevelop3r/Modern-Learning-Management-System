//! Liveness and readiness endpoints used by Kubernetes probes.

use axum::Json;
use axum::extract::{FromRef, State};
use serde::Serialize;
use sqlx::PgPool;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::ApiError;

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthStatus {
    pub status: &'static str,
}

/// Health routes for any app state that can provide the control database pool.
pub fn routes<S>() -> OpenApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
    PgPool: FromRef<S>,
{
    OpenApiRouter::new()
        .routes(routes!(live))
        .routes(routes!(ready))
}

/// Liveness: the process is up and serving HTTP.
#[utoipa::path(
    get,
    path = "/health/live",
    tag = "health",
    responses((status = 200, description = "Service is alive", body = HealthStatus))
)]
async fn live() -> Json<HealthStatus> {
    Json(HealthStatus { status: "ok" })
}

/// Readiness: dependencies (the control database) are reachable.
#[utoipa::path(
    get,
    path = "/health/ready",
    tag = "health",
    responses(
        (status = 200, description = "Service is ready", body = HealthStatus),
        (status = 503, description = "A dependency is unavailable", body = crate::ProblemDetails)
    )
)]
async fn ready(State(pool): State<PgPool>) -> Result<Json<HealthStatus>, ApiError> {
    mlms_db::ping(&pool).await.map_err(|err| {
        tracing::warn!(error = %err, "readiness check failed: control database unreachable");
        ApiError::Unavailable("A dependency is unavailable".into())
    })?;
    Ok(Json(HealthStatus { status: "ok" }))
}
