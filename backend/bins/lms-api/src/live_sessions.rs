//! Live sessions as their own scheduled entity (PLAN.md §7's own session
//! flow), rather than `live.rs`'s always-open ad-hoc room: a teacher
//! schedules a session for a section with a title and a time window, and
//! joining it is gated by that window, not just by who happens to know the
//! room name. A session's own id doubles as its join room name.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_live::LiveRole;
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use std::time::Duration;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::content::can_view;
use crate::courses::section_resource;
use crate::live::{JoinRoomResponse, capture_attendance, issue_room_response, user_display_name};

pub const LIVE_RECORDING: &str = "live_recording";
const RECORDING_PLAYBACK_TTL: Duration = Duration::from_secs(3600);

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_live_sessions, create_live_session))
        .routes(routes!(
            get_live_session,
            update_live_session,
            delete_live_session
        ))
        .routes(routes!(my_live_sessions))
        .routes(routes!(join_live_session))
        .routes(routes!(get_recording, delete_recording))
        .routes(routes!(list_cohosts, add_cohost))
        .routes(routes!(remove_cohost))
        .routes(routes!(list_waiting))
        .routes(routes!(admit_waiting))
        .routes(routes!(deny_waiting))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LiveSession {
    pub id: Uuid,
    pub section_id: Uuid,
    #[schema(example = "Week 4: Loops")]
    pub title: String,
    /// RFC 3339.
    #[schema(example = "2026-11-03T09:00:00Z")]
    pub starts_at: String,
    /// RFC 3339, after `starts_at`.
    #[schema(example = "2026-11-03T09:45:00Z")]
    pub ends_at: String,
    pub recording_enabled: bool,
    pub lobby_enabled: bool,
}

/// `SELECT` for [`LiveSession`] followed by the given clause.
macro_rules! session_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, section_id, title, \
             to_json(starts_at) #>> '{}' AS starts_at, \
             to_json(ends_at) #>> '{}' AS ends_at, \
             recording_enabled, lobby_enabled FROM live_sessions ",
            $rest
        )
    };
}

pub(crate) async fn fetch_session(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<LiveSession, ApiError> {
    sqlx::query_as(session_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such live session".into()))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LiveSessionWithSection {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub session: LiveSession,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LiveSessionBody {
    #[schema(example = "Week 4: Loops")]
    pub title: String,
    /// RFC 3339.
    #[schema(example = "2026-11-03T09:00:00Z")]
    pub starts_at: String,
    /// RFC 3339, after `starts_at`.
    #[schema(example = "2026-11-03T09:45:00Z")]
    pub ends_at: String,
    #[serde(default)]
    pub recording_enabled: bool,
    #[serde(default)]
    pub lobby_enabled: bool,
}

/// Shared with `meetings.rs`: both schedule a titled time window the same
/// way.
pub(crate) fn normalise_title(title: &str) -> Result<String, ApiError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    Ok(title.to_owned())
}

pub(crate) fn invalid_window() -> ApiError {
    ApiError::Unprocessable(
        "starts_at and ends_at must be valid RFC 3339 timestamps, with ends_at after starts_at"
            .into(),
    )
}

/// Both fields must parse as timestamps and `ends_at` must be after
/// `starts_at`; a malformed timestamp on either side and a backwards window
/// are reported identically, as [`invalid_window`].
pub(crate) async fn validate_window(
    conn: &mut PgConnection,
    starts_at: &str,
    ends_at: &str,
) -> Result<(), ApiError> {
    let ok: bool = sqlx::query_scalar("SELECT $1::timestamptz < $2::timestamptz")
        .bind(starts_at)
        .bind(ends_at)
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| invalid_window())?;
    if ok { Ok(()) } else { Err(invalid_window()) }
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

async fn is_cohost(
    conn: &mut PgConnection,
    session_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM live_session_cohosts WHERE session_id = $1 AND user_id = $2)",
    )
    .bind(session_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

/// Whether the caller gets host-level treatment for this one session:
/// holding `live_session.host` at the section, or being designated a
/// co-host of this specific session (see `live_session_cohosts.sql`).
pub(crate) async fn is_privileged(
    access: &Access,
    conn: &mut PgConnection,
    resource: &Resource,
    session_id: Uuid,
) -> Result<bool, ApiError> {
    if access.allows(keys::LIVE_SESSION_HOST, resource) {
        return Ok(true);
    }
    is_cohost(conn, session_id, access.user_id()).await
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/live-sessions",
    tag = "live",
    security(("bearer" = [])),
    request_body = LiveSessionBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Scheduled", body = LiveSession),
        (status = 403, description = "Missing live_session.host for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid title or time window", body = ProblemDetails)
    )
)]
async fn create_live_session(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<LiveSessionBody>,
) -> Result<(StatusCode, Json<LiveSession>), ApiError> {
    let title = normalise_title(&body.title)?;
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::LIVE_SESSION_HOST, &resource)?;
    validate_window(&mut tx, &body.starts_at, &body.ends_at).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO live_sessions \
         (id, section_id, title, starts_at, ends_at, recording_enabled, lobby_enabled, created_by) \
         VALUES ($1, $2, $3, $4::timestamptz, $5::timestamptz, $6, $7, $8)",
    )
    .bind(id)
    .bind(section_id)
    .bind(&title)
    .bind(&body.starts_at)
    .bind(&body.ends_at)
    .bind(body.recording_enabled)
    .bind(body.lobby_enabled)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    let session = fetch_session(&mut tx, id).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "live_session.scheduled",
        "live_session",
        &id.to_string(),
        json!({ "section_id": section_id }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(session)))
}

#[utoipa::path(
    get,
    path = "/v1/sections/{id}/live-sessions",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Ordered by start time", body = [LiveSession]),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_live_sessions(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<LiveSession>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let manages = access.allows(keys::LIVE_SESSION_HOST, &resource);
    if !manages && !can_view(&access, &mut conn, section_id).await? {
        return Err(forbidden());
    }
    let sessions = sqlx::query_as(session_select!("WHERE section_id = $1 ORDER BY starts_at"))
        .bind(section_id)
        .fetch_all(&mut *conn)
        .await?;
    Ok(Json(sessions))
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "OK", body = LiveSession),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn get_live_session(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<LiveSession>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    if !can_view(&access, &mut conn, session.section_id).await? {
        return Err(forbidden());
    }
    Ok(Json(session))
}

#[utoipa::path(
    patch,
    path = "/v1/live-sessions/{id}",
    tag = "live",
    security(("bearer" = [])),
    request_body = LiveSessionBody,
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Updated", body = LiveSession),
        (status = 403, description = "Missing live_session.host for the section", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails),
        (status = 422, description = "Invalid title or time window", body = ProblemDetails)
    )
)]
async fn update_live_session(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<LiveSessionBody>,
) -> Result<Json<LiveSession>, ApiError> {
    let title = normalise_title(&body.title)?;
    let mut tx = access.db().begin().await?;
    let existing = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, existing.section_id).await?;
    access.require(keys::LIVE_SESSION_HOST, &resource)?;
    validate_window(&mut tx, &body.starts_at, &body.ends_at).await?;
    sqlx::query(
        "UPDATE live_sessions SET title = $2, starts_at = $3::timestamptz, \
         ends_at = $4::timestamptz, recording_enabled = $5, lobby_enabled = $6 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(&body.starts_at)
    .bind(&body.ends_at)
    .bind(body.recording_enabled)
    .bind(body.lobby_enabled)
    .execute(&mut *tx)
    .await?;
    let updated = fetch_session(&mut tx, id).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "live_session.updated",
        "live_session",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(updated))
}

#[utoipa::path(
    delete,
    path = "/v1/live-sessions/{id}",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 204, description = "Cancelled"),
        (status = 403, description = "Missing live_session.host for the section", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn delete_live_session(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let existing = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, existing.section_id).await?;
    access.require(keys::LIVE_SESSION_HOST, &resource)?;
    sqlx::query("DELETE FROM live_sessions WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "live_session.cancelled",
        "live_session",
        &id.to_string(),
        json!({ "section_id": existing.section_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A student's own upcoming (not yet ended) sessions across every section
/// they're actively enrolled in -- their "calendar entry" (PLAN.md §7's
/// session flow, step 2), the same shape `timetable::my_timetable` already
/// established for the recurring weekly schedule.
#[utoipa::path(
    get,
    path = "/v1/me/live-sessions",
    tag = "live",
    security(("bearer" = [])),
    responses((status = 200, description = "Ordered by start time", body = [LiveSessionWithSection]))
)]
async fn my_live_sessions(access: Access) -> Result<Json<Vec<LiveSessionWithSection>>, ApiError> {
    let sessions = sqlx::query_as(
        "SELECT ls.id, ls.section_id, ls.title, \
         to_json(ls.starts_at) #>> '{}' AS starts_at, \
         to_json(ls.ends_at) #>> '{}' AS ends_at, \
         ls.recording_enabled, ls.lobby_enabled, \
         s.code AS section_code, c.code AS course_code, c.title AS course_title \
         FROM live_sessions ls \
         JOIN sections s ON s.id = ls.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN enrollments e ON e.section_id = ls.section_id \
         WHERE e.student_user_id = $1 AND e.status = 'active' AND ls.ends_at >= now() \
         ORDER BY ls.starts_at",
    )
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(sessions))
}

/// Either ready to connect, or -- when the session's own `lobby_enabled` is
/// on and the caller isn't privileged -- still waiting for a host or
/// co-host to admit them.
enum JoinOutcome {
    Ready(JoinRoomResponse),
    Pending,
}

impl IntoResponse for JoinOutcome {
    fn into_response(self) -> Response {
        match self {
            JoinOutcome::Ready(body) => (StatusCode::OK, Json(body)).into_response(),
            JoinOutcome::Pending => {
                (StatusCode::ACCEPTED, Json(json!({ "status": "pending" }))).into_response()
            }
        }
    }
}

/// A Join button appears 10 minutes before start (PLAN.md §7's session
/// flow, step 2) -- enforced here too, not just client-side, for anyone not
/// privileged for the session; a host or co-host may join (and start the
/// class) at any time, including after the scheduled end. When the session
/// has a waiting room (`lobby_enabled`), a non-privileged caller gets this
/// same endpoint back as `202 Pending` until a host or co-host admits them
/// (`POST .../waiting/{user_id}/admit`) -- poll it again to find out.
#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/join",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Ready to connect", body = JoinRoomResponse),
        (status = 202, description = "Waiting in the lobby for a host or co-host to admit you"),
        (status = 401, description = "Missing, invalid or foreign token", body = ProblemDetails),
        (status = 403, description = "Not enrolled, joining outside the session's window, or a denied waiting request", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn join_live_session(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<JoinOutcome, ApiError> {
    let db = access.db();
    let mut conn = db.acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    let resource = section_resource(&mut conn, session.section_id).await?;
    let privileged = is_privileged(&access, &mut conn, &resource, id).await?;
    if !privileged && !can_view(&access, &mut conn, session.section_id).await? {
        return Err(forbidden());
    }
    if !privileged {
        let (too_early, too_late): (bool, bool) = sqlx::query_as(
            "SELECT now() < $1::timestamptz - interval '10 minutes', now() > $2::timestamptz",
        )
        .bind(&session.starts_at)
        .bind(&session.ends_at)
        .fetch_one(&mut *conn)
        .await?;
        if too_early {
            return Err(ApiError::Forbidden("This class hasn't started yet".into()));
        }
        if too_late {
            return Err(ApiError::Forbidden("This class has ended".into()));
        }
    }

    let user_id = access.user_id();
    if session.lobby_enabled && !privileged {
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM live_session_waiting WHERE session_id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
        match status.as_deref() {
            Some("admitted") => {}
            Some("denied") => {
                return Err(ApiError::Forbidden(
                    "Your request to join was denied".into(),
                ));
            }
            Some(_) => return Ok(JoinOutcome::Pending),
            None => {
                sqlx::query(
                    "INSERT INTO live_session_waiting (session_id, user_id) VALUES ($1, $2)",
                )
                .bind(id)
                .bind(user_id)
                .execute(&mut *conn)
                .await?;
                return Ok(JoinOutcome::Pending);
            }
        }
    }

    let display_name = user_display_name(db, user_id).await?;
    capture_attendance(db, session.section_id, user_id).await?;
    if session.recording_enabled {
        let inserted = sqlx::query(
            "INSERT INTO live_session_recordings (session_id, status) \
             VALUES ($1, 'pending') ON CONFLICT (session_id) DO NOTHING",
        )
        .bind(id)
        .execute(db)
        .await;
        if let Ok(res) = inserted
            && res.rows_affected() > 0
            && let Err(err) = mlms_jobs::enqueue(
                db,
                LIVE_RECORDING,
                json!({ "session_id": id }),
                Some(&id.to_string()),
            )
            .await
        {
            tracing::warn!(session_id = %id, error = %err, "enqueueing live recording failed");
        }
    }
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
        id.to_string(),
        display_name,
        role,
    )
    .await?;
    Ok(JoinOutcome::Ready(response))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Cohost {
    pub user_id: Uuid,
    pub display_name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CohostBody {
    pub user_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/cohosts",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "OK", body = [Cohost]),
        (status = 403, description = "Missing live_session.host for the section", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn list_cohosts(access: Access, Path(id): Path<Uuid>) -> Result<Json<Vec<Cohost>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    let resource = section_resource(&mut conn, session.section_id).await?;
    access.require(keys::LIVE_SESSION_HOST, &resource)?;
    let cohosts = sqlx::query_as(
        "SELECT c.user_id, u.display_name FROM live_session_cohosts c \
         JOIN users u ON u.id = c.user_id WHERE c.session_id = $1 ORDER BY u.display_name",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(cohosts))
}

#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/cohosts",
    tag = "live",
    security(("bearer" = [])),
    request_body = CohostBody,
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 204, description = "Added"),
        (status = 403, description = "Missing live_session.host for the section", body = ProblemDetails),
        (status = 404, description = "No such live session or user", body = ProblemDetails)
    )
)]
async fn add_cohost(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<CohostBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    access.require(keys::LIVE_SESSION_HOST, &resource)?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(body.user_id)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        return Err(ApiError::NotFound("No such user".into()));
    }
    sqlx::query(
        "INSERT INTO live_session_cohosts (session_id, user_id, added_by) \
         VALUES ($1, $2, $3) ON CONFLICT (session_id, user_id) DO NOTHING",
    )
    .bind(id)
    .bind(body.user_id)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/v1/live-sessions/{id}/cohosts/{user_id}",
    tag = "live",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Live session id"),
        ("user_id" = Uuid, Path, description = "Co-host's user id")
    ),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing live_session.host for the section", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn remove_cohost(
    access: Access,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    access.require(keys::LIVE_SESSION_HOST, &resource)?;
    sqlx::query("DELETE FROM live_session_cohosts WHERE session_id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WaitingParticipant {
    pub user_id: Uuid,
    pub display_name: String,
    pub requested_at: String,
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/waiting",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Pending requests, oldest first", body = [WaitingParticipant]),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn list_waiting(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<WaitingParticipant>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    let resource = section_resource(&mut conn, session.section_id).await?;
    if !is_privileged(&access, &mut conn, &resource, id).await? {
        return Err(forbidden());
    }
    let waiting = sqlx::query_as(
        "SELECT w.user_id, u.display_name, to_json(w.requested_at) #>> '{}' AS requested_at \
         FROM live_session_waiting w JOIN users u ON u.id = w.user_id \
         WHERE w.session_id = $1 AND w.status = 'pending' ORDER BY w.requested_at",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(waiting))
}

async fn decide_waiting(
    access: &Access,
    id: Uuid,
    user_id: Uuid,
    status: &str,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(access, &mut tx, &resource, id).await? {
        return Err(forbidden());
    }
    let updated = sqlx::query(
        "UPDATE live_session_waiting SET status = $3, decided_at = now(), decided_by = $4 \
         WHERE session_id = $1 AND user_id = $2 AND status = 'pending'",
    )
    .bind(id)
    .bind(user_id)
    .bind(status)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(ApiError::NotFound(
            "No pending request for this user".into(),
        ));
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/waiting/{user_id}/admit",
    tag = "live",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Live session id"),
        ("user_id" = Uuid, Path, description = "Waiting user's id")
    ),
    responses(
        (status = 204, description = "Admitted"),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No pending request for this user", body = ProblemDetails)
    )
)]
async fn admit_waiting(
    access: Access,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    decide_waiting(&access, id, user_id, "admitted").await
}

#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/waiting/{user_id}/deny",
    tag = "live",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Live session id"),
        ("user_id" = Uuid, Path, description = "Waiting user's id")
    ),
    responses(
        (status = 204, description = "Denied"),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No pending request for this user", body = ProblemDetails)
    )
)]
async fn deny_waiting(
    access: Access,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    decide_waiting(&access, id, user_id, "denied").await
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LiveSessionRecording {
    pub session_id: Uuid,
    pub status: String,
    pub playback_url: Option<String>,
    pub duration_secs: Option<i32>,
    pub error: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RecordingRow {
    session_id: Uuid,
    status: String,
    manifest_key: Option<String>,
    duration_secs: Option<i32>,
    error: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/recording",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Recording status and playback URL when ready", body = LiveSessionRecording),
        (status = 403, description = "Not enrolled or authorised for this section", body = ProblemDetails),
        (status = 404, description = "No recording found for this live session", body = ProblemDetails)
    )
)]
async fn get_recording(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<LiveSessionRecording>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    if !can_view(&access, &mut conn, session.section_id).await? {
        return Err(ApiError::Forbidden("You cannot view this section".into()));
    }
    let row: Option<RecordingRow> = sqlx::query_as(
        "SELECT session_id, status, manifest_key, duration_secs, error, \
                to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS started_at, \
                to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS completed_at \
         FROM live_session_recordings WHERE session_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    let Some(row) = row else {
        return Err(ApiError::NotFound("No recording for this session".into()));
    };

    let playback_url = match (&row.status[..], &row.manifest_key) {
        ("ready", Some(key)) => {
            let bucket = crate::storage::bucket_name(&state, &access);
            Some(
                mlms_storage::presign_download(&state.storage, &bucket, key, RECORDING_PLAYBACK_TTL)
                    .await
                    .map_err(|err| ApiError::Internal(err.into()))?,
            )
        }
        _ => None,
    };

    Ok(Json(LiveSessionRecording {
        session_id: row.session_id,
        status: row.status,
        playback_url,
        duration_secs: row.duration_secs,
        error: row.error,
        started_at: row.started_at,
        completed_at: row.completed_at,
    }))
}

#[utoipa::path(
    delete,
    path = "/v1/live-sessions/{id}/recording",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 204, description = "Recording deleted"),
        (status = 403, description = "Missing live_session.host for the section", body = ProblemDetails),
        (status = 404, description = "No recording found for this live session", body = ProblemDetails)
    )
)]
async fn delete_recording(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    let resource = section_resource(&mut conn, session.section_id).await?;
    access.require(keys::LIVE_SESSION_HOST, &resource)?;
    drop(conn);

    let mut tx = access.db().begin().await?;
    let manifest_key: Option<Option<String>> = sqlx::query_scalar(
        "DELETE FROM live_session_recordings WHERE session_id = $1 RETURNING manifest_key",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(manifest_key) = manifest_key else {
        return Err(ApiError::NotFound("No recording for this session".into()));
    };

    audit::record(
        &mut tx,
        access.user_id(),
        "live_session.recording_deleted",
        "live_session",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;

    if let Some(key) = manifest_key {
        let bucket = crate::storage::bucket_name(&state, &access);
        if let Err(err) = mlms_storage::delete_object(&state.storage, &bucket, &key).await {
            tracing::warn!(session_id = %id, key = %key, error = %err, "deleting recording object failed");
        }
    }

    Ok(StatusCode::NO_CONTENT)
}
