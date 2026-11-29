//! Real live-class usage metering (PLAN.md §5): the client-reported half
//! of `live_participation` (`live.rs::issue_room_response` records the join
//! half). Client-reported rather than SFU-reported: `media-sfu` has no
//! channel back to `lms-api`/a worker today (they only ever share state
//! through database pools, same as `platform-api`/`lms-api` do), and
//! building one is a
//! much larger change than this metering fix calls for. The tradeoff: a
//! crashed or force-closed client never reports a leave, so that row stays
//! open -- its reader (`platform-api::organizations::organization_usage`)
//! counts it as ongoing for at most four hours rather than
//! silently dropping it or allowing a stale session to grow without limit.

use axum::extract::Path;
use axum::http::StatusCode;
use mlms_http_common::ApiError;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(report_leave))
}

/// Reports that this device left the room `participation_id` was issued
/// for. A no-op (still 204) if it was already reported, belongs to someone
/// else (never revealed as 403/404 -- nothing here is sensitive enough to
/// leak an id's existence over), or doesn't exist.
#[utoipa::path(
    post,
    path = "/v1/live/participation/{id}/leave",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "The join's own `participation_id`, from `JoinRoomResponse`")),
    responses((status = 204, description = "Recorded (or already was, or wasn't this caller's own)"))
)]
async fn report_leave(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    sqlx::query(
        "UPDATE live_participation SET left_at = now() \
         WHERE id = $1 AND user_id = $2 AND left_at IS NULL",
    )
    .bind(id)
    .bind(access.user_id())
    .execute(access.db())
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
