//! In-app notifications (PLAN.md §6's "in-app + email + push" bullet):
//! every notification is recorded by `mlms_notify::notify`, called
//! from `announcements.rs`, `attendance.rs`, `leave_requests.rs` and
//! `bins/workers`; this module owns reading them back, plus letting the signed-in user turn the
//! email or push channel off per notification kind — `mlms_notify` itself
//! enforces the preference this sets, at every one of those call sites.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_notifications))
        .routes(routes!(mark_read))
        .routes(routes!(list_preferences))
        .routes(routes!(set_preference))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Notification {
    pub id: Uuid,
    pub title: String,
    pub body: String,
    pub read: bool,
    pub created_at: String,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct NotificationQuery {
    /// Maximum rows to return (default 50, max 200).
    pub limit: Option<i64>,
    /// RFC3339 cursor (`created_at` of the last seen item) to fetch older notifications.
    pub before: Option<String>,
}

const NOTIFICATION_SELECT: &str = "SELECT id, title, body, read_at IS NOT NULL AS read, \
     to_json(created_at) #>> '{}' AS created_at FROM notifications \
     WHERE user_id = $1 \
       AND ($2::timestamptz IS NULL OR created_at < $2::timestamptz) \
     ORDER BY created_at DESC LIMIT $3";

/// The signed-in user's notifications, newest first, cursor-paginated.
#[utoipa::path(
    get,
    path = "/v1/me/notifications",
    tag = "dashboard",
    security(("bearer" = [])),
    params(NotificationQuery),
    responses((status = 200, description = "Recent notifications, newest first (next cursor in X-Next-Cursor header)", body = [Notification]))
)]
async fn list_notifications(
    access: Access,
    axum::extract::Query(query): axum::extract::Query<NotificationQuery>,
) -> Result<(axum::http::HeaderMap, Json<Vec<Notification>>), ApiError> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let mut rows: Vec<Notification> = sqlx::query_as(NOTIFICATION_SELECT)
        .bind(access.user_id())
        .bind(query.before.as_deref())
        .bind(limit + 1)
        .fetch_all(access.db())
        .await?;

    let has_more = rows.len() as i64 > limit;
    if has_more {
        rows.truncate(limit as usize);
    }

    let mut headers = axum::http::HeaderMap::new();
    if has_more
        && let Some(last) = rows.last()
        && let Ok(val) = axum::http::HeaderValue::from_str(&last.created_at)
    {
        headers.insert(axum::http::HeaderName::from_static("x-next-cursor"), val);
    }
    headers.insert(
        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
        axum::http::HeaderValue::from_static("X-Next-Cursor"),
    );

    Ok((headers, Json(rows)))
}

/// Marks one of the signed-in user's own notifications read. A no-op if
/// it's already read or doesn't belong to them — never reveals whether it
/// exists at all to someone else, the same shape `announcement_reads`
/// already has.
#[utoipa::path(
    post,
    path = "/v1/me/notifications/{id}/read",
    tag = "dashboard",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Notification id")),
    responses((status = 204, description = "Marked read"))
)]
async fn mark_read(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    sqlx::query(
        "UPDATE notifications SET read_at = now() \
         WHERE id = $1 AND user_id = $2 AND read_at IS NULL",
    )
    .bind(id)
    .bind(access.user_id())
    .execute(access.db())
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NotificationPreference {
    /// One of `announcement`, `absence_alert`, `leave_decision`,
    /// `assignment_reminder`, `class_reminder`, `message`,
    /// `meeting_reminder`.
    pub kind: String,
    pub email: bool,
    pub push: bool,
}

/// Every known notification kind, defaulting to both channels on for one
/// the signed-in user has never set — the same default `mlms_notify`
/// itself falls back to when nothing is stored.
#[utoipa::path(
    get,
    path = "/v1/me/notification-preferences",
    tag = "dashboard",
    security(("bearer" = [])),
    responses((status = 200, description = "Every notification kind, with its current email/push setting", body = [NotificationPreference]))
)]
async fn list_preferences(access: Access) -> Result<Json<Vec<NotificationPreference>>, ApiError> {
    let rows: Vec<(String, bool, bool)> =
        sqlx::query_as("SELECT kind, email, push FROM notification_preferences WHERE user_id = $1")
            .bind(access.user_id())
            .fetch_all(access.db())
            .await?;
    let stored: HashMap<String, (bool, bool)> = rows
        .into_iter()
        .map(|(kind, email, push)| (kind, (email, push)))
        .collect();
    Ok(Json(
        mlms_notify::kinds::ALL
            .iter()
            .map(|&kind| {
                let (email, push) = stored.get(kind).copied().unwrap_or((true, true));
                NotificationPreference {
                    kind: kind.to_owned(),
                    email,
                    push,
                }
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetPreferenceBody {
    pub email: bool,
    pub push: bool,
}

#[utoipa::path(
    put,
    path = "/v1/me/notification-preferences/{kind}",
    tag = "dashboard",
    security(("bearer" = [])),
    request_body = SetPreferenceBody,
    params(("kind" = String, Path, description = "One of the known notification kinds")),
    responses(
        (status = 200, description = "Updated", body = NotificationPreference),
        (status = 422, description = "Unknown kind", body = ProblemDetails)
    )
)]
async fn set_preference(
    access: Access,
    Path(kind): Path<String>,
    Json(body): Json<SetPreferenceBody>,
) -> Result<Json<NotificationPreference>, ApiError> {
    if !mlms_notify::kinds::is_known(&kind) {
        return Err(ApiError::Unprocessable("Unknown notification kind".into()));
    }
    sqlx::query(
        "INSERT INTO notification_preferences (user_id, kind, email, push) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (user_id, kind) DO UPDATE SET email = $3, push = $4, updated_at = now()",
    )
    .bind(access.user_id())
    .bind(&kind)
    .bind(body.email)
    .bind(body.push)
    .execute(access.db())
    .await?;
    Ok(Json(NotificationPreference {
        kind,
        email: body.email,
        push: body.push,
    }))
}
