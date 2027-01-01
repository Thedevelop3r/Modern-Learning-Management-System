//! Outgoing webhooks for organisation events (`student.created`,
//! `invoice.paid`, `grade.published`, etc.). Deliveries are enqueued onto
//! `mlms_jobs` (`webhook_delivery`) and signed with HMAC-SHA256 by `workers`.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;

/// Job kind shared with `workers::WEBHOOK_DELIVERY`.
pub const WEBHOOK_DELIVERY: &str = "webhook_delivery";

pub const SUPPORTED_EVENTS: &[&str] = &[
    "student.created",
    "invoice.paid",
    "grade.published",
    "enrollment.created",
    "attendance.marked",
];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_webhooks, create_webhook))
        .routes(routes!(delete_webhook))
        .routes(routes!(list_deliveries))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WebhookEndpoint {
    pub id: Uuid,
    pub url: String,
    pub events: Vec<String>,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedWebhook {
    #[serde(flatten)]
    pub endpoint: WebhookEndpoint,
    /// Signing secret shown once at creation; used to verify `X-MLMS-Signature`.
    pub secret: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWebhookBody {
    pub url: String,
    pub events: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WebhookDelivery {
    pub id: Uuid,
    pub endpoint_id: Uuid,
    pub event_type: String,
    pub status_code: Option<i32>,
    pub attempt: i32,
    pub succeeded: bool,
    pub error: Option<String>,
    pub delivered_at: String,
}

fn validate_url(raw: &str) -> Result<String, ApiError> {
    let url = raw.trim();
    if url.len() > 2048 || (!url.starts_with("https://") && !url.starts_with("http://")) {
        return Err(ApiError::Unprocessable(
            "Webhook URL must start with https:// or http:// (max 2048 chars)".into(),
        ));
    }
    Ok(url.to_owned())
}

fn validate_events(events: &[String]) -> Result<Vec<String>, ApiError> {
    if events.is_empty() {
        return Err(ApiError::Unprocessable(
            "Select at least one webhook event".into(),
        ));
    }
    let mut cleaned = Vec::with_capacity(events.len());
    for event in events {
        let e = event.trim();
        if !SUPPORTED_EVENTS.contains(&e) {
            return Err(ApiError::Unprocessable(format!(
                "Unknown webhook event \"{e}\"; supported: {}",
                SUPPORTED_EVENTS.join(", ")
            )));
        }
        if !cleaned.iter().any(|existing: &String| existing == e) {
            cleaned.push(e.to_owned());
        }
    }
    Ok(cleaned)
}

fn generate_secret() -> String {
    let bytes: [u8; 32] = rand::random();
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Enqueues a signed webhook delivery job for every active endpoint subscribed
/// to `event_type`. Best-effort: logs failures without failing the caller.
pub(crate) async fn dispatch(pool: &PgPool, event_type: &str, payload: Value) {
    let endpoint_ids: Vec<Uuid> = match sqlx::query_scalar(
        "SELECT id FROM webhook_endpoints WHERE active AND $1 = ANY(events)",
    )
    .bind(event_type)
    .fetch_all(pool)
    .await
    {
        Ok(ids) => ids,
        Err(err) => {
            tracing::warn!(event_type, error = %err, "looking up webhook endpoints failed");
            return;
        }
    };
    for endpoint_id in endpoint_ids {
        if let Err(err) = mlms_jobs::enqueue(
            pool,
            WEBHOOK_DELIVERY,
            json!({
                "endpoint_id": endpoint_id,
                "event_type": event_type,
                "payload": payload,
            }),
            None,
        )
        .await
        {
            tracing::warn!(%endpoint_id, event_type, error = %err, "enqueuing webhook delivery failed");
        }
    }
}

#[utoipa::path(
    get,
    path = "/v1/webhooks",
    tag = "settings",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Registered webhook endpoints", body = [WebhookEndpoint]),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn list_webhooks(access: Access) -> Result<Json<Vec<WebhookEndpoint>>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let rows: Vec<WebhookEndpoint> = sqlx::query_as(
        "SELECT id, url, events, active, to_json(created_at) #>> '{}' AS created_at \
         FROM webhook_endpoints ORDER BY created_at DESC",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/v1/webhooks",
    tag = "settings",
    security(("bearer" = [])),
    request_body = CreateWebhookBody,
    responses(
        (status = 201, description = "Webhook registered (signing secret returned once)", body = CreatedWebhook),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid URL or events", body = ProblemDetails)
    )
)]
async fn create_webhook(
    access: Access,
    Json(body): Json<CreateWebhookBody>,
) -> Result<(StatusCode, Json<CreatedWebhook>), ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let url = validate_url(&body.url)?;
    let events = validate_events(&body.events)?;
    let id = new_id();
    let secret = generate_secret();

    let mut tx = access.db().begin().await?;
    let endpoint: WebhookEndpoint = sqlx::query_as(
        "INSERT INTO webhook_endpoints (id, url, secret, events, created_by) \
         VALUES ($1, $2, $3, $4, $5) \
         RETURNING id, url, events, active, to_json(created_at) #>> '{}' AS created_at",
    )
    .bind(id)
    .bind(&url)
    .bind(&secret)
    .bind(&events)
    .bind(access.user_id())
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "webhook.created",
        "webhook_endpoint",
        &id.to_string(),
        json!({ "url": url, "events": events }),
    )
    .await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(CreatedWebhook { endpoint, secret })))
}

#[utoipa::path(
    delete,
    path = "/v1/webhooks/{id}",
    tag = "settings",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Webhook endpoint id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such webhook", body = ProblemDetails)
    )
)]
async fn delete_webhook(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let result = sqlx::query("DELETE FROM webhook_endpoints WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such webhook endpoint".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "webhook.deleted",
        "webhook_endpoint",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/webhooks/{id}/deliveries",
    tag = "settings",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Webhook endpoint id")),
    responses(
        (status = 200, description = "Recent delivery attempts (up to 50)", body = [WebhookDelivery]),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn list_deliveries(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<WebhookDelivery>>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let rows: Vec<WebhookDelivery> = sqlx::query_as(
        "SELECT id, endpoint_id, event_type, status_code, attempt, succeeded, error, \
         to_json(delivered_at) #>> '{}' AS delivered_at \
         FROM webhook_deliveries WHERE endpoint_id = $1 \
         ORDER BY delivered_at DESC LIMIT 50",
    )
    .bind(id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_urls_and_events() {
        assert!(validate_url("https://sis.example.edu/hook").is_ok());
        assert!(validate_url("ftp://bad.example.edu").is_err());
        assert_eq!(
            validate_events(&["student.created".into(), "student.created".into()])
                .expect("valid"),
            vec!["student.created"]
        );
        assert!(validate_events(&[]).is_err());
        assert!(validate_events(&["unknown.event".into()]).is_err());
    }
}
