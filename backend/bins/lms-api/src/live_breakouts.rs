//! Breakout rooms (PLAN.md §6): a host or co-host splits
//! a live session's participants into numbered sub-rooms, each joined the
//! same way as the main session -- reusing `live_sessions.rs`'s own
//! room-token issuance, just for a different room name
//! (`{session_id}-breakout-{n}`, which still satisfies `is_valid_room_name`
//! since a UUID is already all lowercase hex and hyphens). Ending breakout
//! mode is just clearing every assignment; there's no separate "state" to
//! track beyond who's currently assigned where.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_live::LiveRole;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::content::can_view;
use crate::courses::section_resource;
use crate::live::{JoinRoomResponse, capture_attendance, issue_room_response, user_display_name};
use crate::live_sessions::{fetch_session, is_privileged};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            list_breakout_assignments,
            set_breakout_assignments,
            clear_breakout_assignments
        ))
        .routes(routes!(my_breakout_room))
        .routes(routes!(join_breakout_room))
}

const MAX_ROOM_NUMBER: i16 = 50;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct BreakoutAssignment {
    pub user_id: Uuid,
    pub display_name: String,
    pub room_number: i16,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BreakoutAssignmentInput {
    pub user_id: Uuid,
    #[schema(example = 1)]
    pub room_number: i16,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetBreakoutAssignmentsBody {
    /// Replaces every assignment for the session with exactly this set.
    pub assignments: Vec<BreakoutAssignmentInput>,
}

fn breakout_room_name(session_id: Uuid, room_number: i16) -> String {
    format!("{session_id}-breakout-{room_number}")
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/breakout-rooms",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Every current assignment", body = [BreakoutAssignment]),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn list_breakout_assignments(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<BreakoutAssignment>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    let resource = section_resource(&mut conn, session.section_id).await?;
    if !is_privileged(&access, &mut conn, &resource, id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    let assignments = sqlx::query_as(
        "SELECT a.user_id, u.display_name, a.room_number \
         FROM live_session_breakout_assignments a JOIN users u ON u.id = a.user_id \
         WHERE a.session_id = $1 ORDER BY a.room_number, u.display_name",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(assignments))
}

#[utoipa::path(
    put,
    path = "/v1/live-sessions/{id}/breakout-rooms",
    tag = "live",
    security(("bearer" = [])),
    request_body = SetBreakoutAssignmentsBody,
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Replaced", body = [BreakoutAssignment]),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails),
        (status = 422, description = "An invalid room_number, or a duplicate user_id", body = ProblemDetails)
    )
)]
async fn set_breakout_assignments(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<SetBreakoutAssignmentsBody>,
) -> Result<Json<Vec<BreakoutAssignment>>, ApiError> {
    for assignment in &body.assignments {
        if assignment.room_number < 1 || assignment.room_number > MAX_ROOM_NUMBER {
            return Err(ApiError::Unprocessable(format!(
                "room_number must be between 1 and {MAX_ROOM_NUMBER}"
            )));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for assignment in &body.assignments {
        if !seen.insert(assignment.user_id) {
            return Err(ApiError::Unprocessable(
                "Each user can only be assigned once".into(),
            ));
        }
    }

    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(&access, &mut tx, &resource, id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    sqlx::query("DELETE FROM live_session_breakout_assignments WHERE session_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for assignment in &body.assignments {
        sqlx::query(
            "INSERT INTO live_session_breakout_assignments (session_id, user_id, room_number) \
             VALUES ($1, $2, $3)",
        )
        .bind(id)
        .bind(assignment.user_id)
        .bind(assignment.room_number)
        .execute(&mut *tx)
        .await?;
    }
    let assignments = sqlx::query_as(
        "SELECT a.user_id, u.display_name, a.room_number \
         FROM live_session_breakout_assignments a JOIN users u ON u.id = a.user_id \
         WHERE a.session_id = $1 ORDER BY a.room_number, u.display_name",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(assignments))
}

#[utoipa::path(
    delete,
    path = "/v1/live-sessions/{id}/breakout-rooms",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 204, description = "Everyone back in the main room"),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn clear_breakout_assignments(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(&access, &mut tx, &resource, id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    sqlx::query("DELETE FROM live_session_breakout_assignments WHERE session_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/breakout-rooms/mine",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "`null` if not currently assigned to one", body = Option<i16>),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn my_breakout_room(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<Option<i16>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    if !can_view(&access, &mut conn, session.section_id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    let room_number: Option<i16> = sqlx::query_scalar(
        "SELECT room_number FROM live_session_breakout_assignments \
         WHERE session_id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(access.user_id())
    .fetch_optional(&mut *conn)
    .await?;
    Ok(Json(room_number))
}

/// A host or co-host may visit any breakout room; anyone else may only
/// join the one they're assigned to.
#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/breakout-rooms/{number}/join",
    tag = "live",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Live session id"),
        ("number" = i16, Path, description = "Breakout room number")
    ),
    responses(
        (status = 200, description = "Ready to connect", body = JoinRoomResponse),
        (status = 403, description = "Not assigned to this breakout room", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn join_breakout_room(
    State(state): State<AppState>,
    access: Access,
    Path((id, number)): Path<(Uuid, i16)>,
) -> Result<Json<JoinRoomResponse>, ApiError> {
    let db = access.db();
    let mut conn = db.acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    let resource = section_resource(&mut conn, session.section_id).await?;
    let privileged = is_privileged(&access, &mut conn, &resource, id).await?;
    if !privileged {
        let my_room: Option<i16> = sqlx::query_scalar(
            "SELECT room_number FROM live_session_breakout_assignments \
             WHERE session_id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(access.user_id())
        .fetch_optional(&mut *conn)
        .await?;
        if my_room != Some(number) {
            return Err(ApiError::Forbidden(
                "You're not assigned to this breakout room".into(),
            ));
        }
    }

    let user_id = access.user_id();
    let display_name = user_display_name(db, user_id).await?;
    capture_attendance(db, session.section_id, user_id).await?;
    let role = if privileged {
        LiveRole::Host
    } else {
        LiveRole::Viewer
    };
    let response = issue_room_response(
        &state,
        db,
        user_id,
        access.user.tenant.record.context.tenant_id.as_uuid(),
        breakout_room_name(id, number),
        display_name,
        role,
    )
    .await?;
    Ok(Json(response))
}
