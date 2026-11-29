//! Joining live rooms (PLAN.md §7).
//!
//! This module's own `join_room` is the original always-open ad-hoc room:
//! any active user may join any room name in their organisation, with no
//! schedule. `live_sessions.rs` now covers the real class flow (a teacher
//! schedules a session, students join it within its window); this one
//! stays as-is for anything not tied to a scheduled session. As a
//! lightweight bridge to attendance tracking, a room name that happens to
//! be a section's id is treated as that section's room: a student joining
//! it who's actively enrolled gets an automatic `present` attendance record
//! for today (never overwriting a record already there, manual or
//! automatic). `capture_attendance`, `user_display_name` and
//! `issue_room_response` are shared with `live_sessions::join_live_session`.

use std::time::{Duration, SystemTime};

use axum::Json;
use axum::extract::{Path, State};
use mlms_core::{TenantId, new_id};
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_live::{LiveRole, RoomGrant, is_valid_room_name, turn_credentials};
use serde::Serialize;
use sqlx::PgPool;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;

/// Tenant roles that run a class. Everyone else joins as a viewer.
const HOST_ROLES: &[&str] = &["owner", "admin", "teacher"];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(join_room))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct JoinRoomResponse {
    #[schema(example = "physics-9a")]
    pub room: String,
    #[schema(value_type = String, example = "host")]
    pub role: LiveRole,
    /// Room token for the signalling `join` message.
    pub token: String,
    /// Seconds until the room token expires; join before then.
    pub expires_in: u64,
    #[schema(example = "wss://live.modernlms.app/v1/signal")]
    pub signalling_url: String,
    pub ice_servers: Vec<IceServer>,
    /// Identifies this join for `POST /v1/live/participation/{id}/leave`
    /// (`usage.rs`'s real live-minutes metering, PLAN.md §5): report a
    /// leave with this id when the client actually disconnects, so the
    /// window between join and leave can be counted as live minutes used.
    /// Best-effort -- a client that crashes or is force-closed never reports
    /// one, leaving that row open (see `usage.rs`'s own doc comment for how
    /// that's handled).
    pub participation_id: Uuid,
}

/// An `RTCIceServer` entry.
#[derive(Debug, Serialize, ToSchema)]
pub struct IceServer {
    pub urls: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// If the joining user is an actively enrolled student in the section named
/// by `section_id`, records a `present` attendance row for today unless one
/// already exists (manual or automatic). Shared by the ad-hoc room join
/// below and `live_sessions::join_live_session`.
pub(crate) async fn capture_attendance(
    db: &sqlx::PgPool,
    section_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let enrolled: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM enrollments \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
    )
    .bind(section_id)
    .bind(user_id)
    .fetch_one(db)
    .await?;
    if !enrolled {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO attendance_records \
         (id, section_id, session_date, student_user_id, status, note) \
         VALUES ($1, $2, current_date, $3, 'present', 'Auto-captured from live class join') \
         ON CONFLICT (section_id, session_date, student_user_id) DO NOTHING",
    )
    .bind(new_id())
    .bind(section_id)
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(())
}

pub fn live_role(roles: &[String]) -> LiveRole {
    if roles.iter().any(|role| HOST_ROLES.contains(&role.as_str())) {
        LiveRole::Host
    } else {
        LiveRole::Viewer
    }
}

/// An active user's display name, or `Unauthorized` if their account is
/// missing or suspended.
pub(crate) async fn user_display_name(db: &PgPool, user_id: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1 AND status = 'active'")
        .bind(user_id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::Unauthorized)
}

/// Issues a room token, signalling URL and ICE servers for `room`, and
/// records a `live_participation` row for real usage metering (`usage.rs`).
/// Shared by the ad-hoc room join below, `live_breakouts.rs`,
/// `live_sessions::join_live_session` and `meetings::join_meeting`, which
/// each work out `room` and `role` their own way before calling this.
pub(crate) async fn issue_room_response(
    state: &AppState,
    db: &PgPool,
    user_id: Uuid,
    tenant_id: Uuid,
    room: String,
    display_name: String,
    role: LiveRole,
) -> Result<JoinRoomResponse, ApiError> {
    let participation_id = new_id();
    sqlx::query("INSERT INTO live_participation (id, room, user_id) VALUES ($1, $2, $3)")
        .bind(participation_id)
        .bind(&room)
        .bind(user_id)
        .execute(db)
        .await?;

    let (token, claims) = state
        .room_tokens
        .issue(RoomGrant {
            user_id,
            tenant_id: TenantId::from_uuid(tenant_id),
            room: room.clone(),
            display_name,
            role,
        })
        .map_err(anyhow::Error::from)?;

    let live = &state.live;
    let mut ice_servers = Vec::new();
    if !live.stun_urls.is_empty() {
        ice_servers.push(IceServer {
            urls: live.stun_urls.clone(),
            username: None,
            credential: None,
        });
    }
    if !live.turn_urls.is_empty() {
        let (username, credential) = turn_credentials(
            live.turn_secret.as_bytes(),
            &user_id.to_string(),
            Duration::from_secs(live.turn_credential_ttl_secs),
            SystemTime::now(),
        );
        ice_servers.push(IceServer {
            urls: live.turn_urls.clone(),
            username: Some(username),
            credential: Some(credential),
        });
    }

    Ok(JoinRoomResponse {
        room,
        role,
        token,
        expires_in: claims.exp - claims.iat,
        signalling_url: live.signalling_url.clone(),
        ice_servers,
        participation_id,
    })
}

/// Issues a room token, signalling URL and ICE servers for a live room.
#[utoipa::path(
    post,
    path = "/v1/live/rooms/{room}/join",
    tag = "live",
    security(("bearer" = [])),
    params(("room" = String, Path, description = "Room name: lowercase letters, digits and hyphens")),
    responses(
        (status = 200, description = "Ready to connect", body = JoinRoomResponse),
        (status = 401, description = "Missing, invalid or foreign token", body = ProblemDetails),
        (status = 403, description = "Temporary password not yet changed, or two-factor authentication required first", body = ProblemDetails),
        (status = 422, description = "Invalid room name", body = ProblemDetails)
    )
)]
async fn join_room(
    State(state): State<AppState>,
    access: Access,
    Path(room): Path<String>,
) -> Result<Json<JoinRoomResponse>, ApiError> {
    if !is_valid_room_name(&room) {
        return Err(ApiError::Unprocessable(
            "Room names use lowercase letters, digits and hyphens, up to 64 characters".into(),
        ));
    }

    let user_id = access.user_id();
    let db = access.db();
    let display_name = user_display_name(db, user_id).await?;
    let roles: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT role FROM role_assignments WHERE user_id = $1")
            .bind(user_id)
            .fetch_all(db)
            .await?;
    let role = live_role(&roles);

    if let Ok(section_id) = room.parse::<Uuid>() {
        capture_attendance(db, section_id, user_id).await?;
    }

    let response = issue_room_response(
        &state,
        db,
        user_id,
        access.user.tenant.record.context.tenant_id.as_uuid(),
        room,
        display_name,
        role,
    )
    .await?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_admins_and_teachers_host() {
        for role in ["owner", "admin", "teacher"] {
            assert_eq!(live_role(&[role.to_owned()]), LiveRole::Host, "{role}");
        }
        assert_eq!(live_role(&["student".to_owned()]), LiveRole::Viewer);
        assert_eq!(live_role(&[]), LiveRole::Viewer);
    }
}
