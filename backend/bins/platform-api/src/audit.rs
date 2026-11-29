//! Platform console audit log (PLAN.md §6). Entries are written in the
//! same transaction as the change they describe.

use axum::Json;
use axum::extract::{Query, State};
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::staff_auth::PlatformAccess;

const DEFAULT_PAGE: i64 = 50;
const MAX_PAGE: i64 = 200;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list_audit_log))
}

pub async fn record(
    conn: &mut PgConnection,
    actor: Uuid,
    action: &str,
    target_type: &str,
    target_id: &str,
    details: serde_json::Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO platform_audit_log (id, staff_id, action, target_type, target_id, details) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(new_id())
    .bind(actor)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(details)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct AuditQuery {
    /// Entries per page (1-200, default 50).
    pub limit: Option<i64>,
    /// Return entries older than this entry id (from the previous page).
    pub before: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuditEntry {
    pub id: Uuid,
    /// RFC 3339 timestamp.
    pub occurred_at: String,
    pub staff_id: Option<Uuid>,
    pub staff_name: Option<String>,
    #[schema(example = "organization.suspended")]
    pub action: String,
    pub target_type: String,
    pub target_id: String,
    #[schema(value_type = Object)]
    pub details: serde_json::Value,
}

type AuditRow = (
    Uuid,
    String,
    Option<Uuid>,
    Option<String>,
    String,
    String,
    String,
    serde_json::Value,
);

/// Actions taken from the platform console, newest first.
#[utoipa::path(
    get,
    path = "/v1/platform/audit-log",
    tag = "platform",
    security(("bearer" = [])),
    params(AuditQuery),
    responses(
        (status = 200, description = "Audit entries, newest first", body = [AuditEntry]),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails)
    )
)]
async fn list_audit_log(
    State(state): State<AppState>,
    _access: PlatformAccess,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);

    let rows: Vec<AuditRow> = sqlx::query_as(
        "SELECT a.id, to_json(a.occurred_at) #>> '{}', a.staff_id, p.display_name, \
                a.action, a.target_type, a.target_id, a.details \
         FROM platform_audit_log a \
         LEFT JOIN platform_staff p ON p.id = a.staff_id \
         WHERE $1::uuid IS NULL \
            OR (a.occurred_at, a.id) < (SELECT occurred_at, id FROM platform_audit_log WHERE id = $1) \
         ORDER BY a.occurred_at DESC, a.id DESC \
         LIMIT $2",
    )
    .bind(query.before)
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(
                |(
                    id,
                    occurred_at,
                    staff_id,
                    staff_name,
                    action,
                    target_type,
                    target_id,
                    details,
                )| {
                    AuditEntry {
                        id,
                        occurred_at,
                        staff_id,
                        staff_name,
                        action,
                        target_type,
                        target_id,
                        details,
                    }
                },
            )
            .collect(),
    ))
}
