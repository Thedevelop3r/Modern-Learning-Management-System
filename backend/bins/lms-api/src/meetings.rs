//! Staff and parent-teacher meetings (PLAN.md §6's own "Staff
//! meetings (non-class meetings), parent-teacher meetings" clause): a
//! scheduled, joinable room like `live_sessions.rs`'s class sessions, but
//! for an explicit list of invited people rather than a course section's
//! enrolled students. Reuses the same underlying room primitives
//! (`live.rs`'s `issue_room_response`/`user_display_name`) -- a meeting is
//! "a live-class type" in the sense PLAN.md names it, not a parallel video
//! system.
//!
//! Anyone who may host any live room (owner, admin or teacher -- the same
//! `live::live_role` check `live.rs`'s own ad-hoc room join already makes;
//! a meeting has no course-structure resource to scope an RBAC permission
//! against) may schedule one and invite anyone in the organisation to it,
//! staff or guardian. The creator is always an invitee too (added
//! automatically) and joins as the meeting's host; every other invitee
//! joins as a **speaker**, not a viewer -- both sides of a parent-teacher
//! conversation need to publish audio and video, unlike a class where most
//! students stay passive.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_live::LiveRole;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::live::{JoinRoomResponse, issue_room_response, live_role, user_display_name};
use crate::live_sessions::{normalise_title, validate_window};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_meetings, create_meeting))
        .routes(routes!(get_meeting, delete_meeting))
        .routes(routes!(join_meeting))
        .routes(routes!(list_participants, add_participant))
        .routes(routes!(remove_participant))
        .routes(routes!(search_guardian))
}

const KINDS: &[&str] = &["staff", "parent_teacher"];

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn normalise_kind(kind: &str) -> Result<String, ApiError> {
    if KINDS.contains(&kind) {
        Ok(kind.to_owned())
    } else {
        Err(ApiError::Unprocessable(
            "kind must be \"staff\" or \"parent_teacher\"".into(),
        ))
    }
}

async fn caller_may_host(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, ApiError> {
    let roles: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT role FROM role_assignments WHERE user_id = $1")
            .bind(user_id)
            .fetch_all(&mut *conn)
            .await?;
    Ok(live_role(&roles) == LiveRole::Host)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Meeting {
    pub id: Uuid,
    /// `staff` or `parent_teacher`.
    pub kind: String,
    #[schema(example = "Term 1 parent-teacher conferences: Ali Raza")]
    pub title: String,
    /// RFC 3339.
    #[schema(example = "2026-11-03T09:00:00Z")]
    pub starts_at: String,
    /// RFC 3339, after `starts_at`.
    #[schema(example = "2026-11-03T09:30:00Z")]
    pub ends_at: String,
    pub recording_enabled: bool,
    pub notes: Option<String>,
    pub created_by: Uuid,
    /// Set when this occurrence was created as part of a
    /// `repeat_weekly_count > 1` request; every occurrence in that series
    /// shares the same id. `None` for a single (non-repeating) meeting.
    pub series_id: Option<Uuid>,
}

/// `SELECT` for [`Meeting`] followed by the given clause.
macro_rules! meeting_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, kind, title, \
             to_json(starts_at) #>> '{}' AS starts_at, \
             to_json(ends_at) #>> '{}' AS ends_at, \
             recording_enabled, notes, created_by, series_id FROM meetings ",
            $rest
        )
    };
}

async fn fetch_meeting(conn: &mut PgConnection, id: Uuid) -> Result<Meeting, ApiError> {
    sqlx::query_as(meeting_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such meeting".into()))
}

async fn is_participant(
    conn: &mut PgConnection,
    meeting_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM meeting_participants WHERE meeting_id = $1 AND user_id = $2)",
    )
    .bind(meeting_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Participant {
    pub user_id: Uuid,
    pub display_name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MeetingBody {
    /// `staff` or `parent_teacher`.
    pub kind: String,
    #[schema(example = "Term 1 parent-teacher conferences: Ali Raza")]
    pub title: String,
    /// RFC 3339.
    #[schema(example = "2026-11-03T09:00:00Z")]
    pub starts_at: String,
    /// RFC 3339, after `starts_at`.
    #[schema(example = "2026-11-03T09:30:00Z")]
    pub ends_at: String,
    #[serde(default)]
    pub recording_enabled: bool,
    pub notes: Option<String>,
    /// Other people to invite; the caller is always added automatically.
    #[serde(default)]
    pub participant_user_ids: Vec<Uuid>,
    /// Repeats this meeting weekly, starting from `starts_at`/`ends_at`;
    /// `1` (the default) means just this one occurrence. Every occurrence
    /// gets its own row and the same invitee list, linked by a shared
    /// `series_id` -- `DELETE .../meetings/{id}?whole_series=true` cancels
    /// every not-yet-ended occurrence in one call. Capped at 12 (a term's
    /// worth of weekly parent-teacher slots, roughly).
    #[serde(default = "one_occurrence")]
    pub repeat_weekly_count: i32,
}

fn one_occurrence() -> i32 {
    1
}

/// Schedules a staff or parent-teacher meeting (or, with
/// `repeat_weekly_count > 1`, a weekly series of them), inviting the caller
/// and every id in `participant_user_ids` (unknown ids are refused).
/// Returns the first occurrence; `GET /v1/me/meetings` lists the rest.
#[utoipa::path(
    post,
    path = "/v1/meetings",
    tag = "live",
    security(("bearer" = [])),
    request_body = MeetingBody,
    responses(
        (status = 201, description = "Scheduled", body = Meeting),
        (status = 403, description = "Not an owner, admin or teacher", body = ProblemDetails),
        (status = 422, description = "Invalid kind, title, time window, repeat count or an unknown participant", body = ProblemDetails)
    )
)]
async fn create_meeting(
    access: Access,
    Json(body): Json<MeetingBody>,
) -> Result<(StatusCode, Json<Meeting>), ApiError> {
    let mut tx = access.db().begin().await?;
    if !caller_may_host(&mut tx, access.user_id()).await? {
        return Err(forbidden());
    }
    let kind = normalise_kind(&body.kind)?;
    let title = normalise_title(&body.title)?;
    validate_window(&mut tx, &body.starts_at, &body.ends_at).await?;
    if !(1..=12).contains(&body.repeat_weekly_count) {
        return Err(ApiError::Unprocessable(
            "repeat_weekly_count must be between 1 and 12".into(),
        ));
    }

    let mut participants: Vec<Uuid> = body.participant_user_ids;
    let mut seen = HashSet::with_capacity(participants.len() + 1);
    participants.retain(|user_id| seen.insert(*user_id));
    if !participants.contains(&access.user_id()) {
        participants.push(access.user_id());
    }
    for &user_id in &participants {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(ApiError::Unprocessable(format!("No such user: {user_id}")));
        }
    }

    let series_id = (body.repeat_weekly_count > 1).then(new_id);
    let mut first_id = None;
    for occurrence in 0..body.repeat_weekly_count {
        let id = new_id();
        sqlx::query(
            "INSERT INTO meetings \
             (id, kind, title, starts_at, ends_at, recording_enabled, notes, created_by, series_id) \
             VALUES ($1, $2, $3, $4::timestamptz + make_interval(days => $9), \
                     $5::timestamptz + make_interval(days => $9), $6, $7, $8, $10)",
        )
        .bind(id)
        .bind(&kind)
        .bind(&title)
        .bind(&body.starts_at)
        .bind(&body.ends_at)
        .bind(body.recording_enabled)
        .bind(&body.notes)
        .bind(access.user_id())
        .bind(7 * occurrence)
        .bind(series_id)
        .execute(&mut *tx)
        .await?;
        for user_id in &participants {
            sqlx::query("INSERT INTO meeting_participants (meeting_id, user_id) VALUES ($1, $2)")
                .bind(id)
                .bind(user_id)
                .execute(&mut *tx)
                .await?;
        }
        first_id.get_or_insert(id);
    }
    let first_id = first_id.expect("repeat_weekly_count validated to be at least 1");
    let meeting = fetch_meeting(&mut tx, first_id).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "meeting.scheduled",
        "meeting",
        &first_id.to_string(),
        json!({ "kind": kind, "occurrences": body.repeat_weekly_count }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(meeting)))
}

/// The caller's own upcoming (not yet ended) meetings, ordered by start
/// time -- the same "my calendar entries" shape `live_sessions::my_live_sessions`
/// and `timetable::my_timetable` already established.
#[utoipa::path(
    get,
    path = "/v1/me/meetings",
    tag = "live",
    security(("bearer" = [])),
    responses((status = 200, description = "Ordered by start time", body = [Meeting]))
)]
async fn list_meetings(access: Access) -> Result<Json<Vec<Meeting>>, ApiError> {
    let meetings = sqlx::query_as(meeting_select!(
        "m JOIN meeting_participants p ON p.meeting_id = m.id \
         WHERE p.user_id = $1 AND m.ends_at >= now() ORDER BY m.starts_at"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(meetings))
}

#[utoipa::path(
    get,
    path = "/v1/meetings/{id}",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Meeting id")),
    responses(
        (status = 200, description = "OK", body = Meeting),
        (status = 403, description = "Not invited to this meeting", body = ProblemDetails),
        (status = 404, description = "No such meeting", body = ProblemDetails)
    )
)]
async fn get_meeting(access: Access, Path(id): Path<Uuid>) -> Result<Json<Meeting>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let meeting = fetch_meeting(&mut conn, id).await?;
    if !is_participant(&mut conn, id, access.user_id()).await? {
        return Err(forbidden());
    }
    Ok(Json(meeting))
}

#[utoipa::path(
    get,
    path = "/v1/meetings/{id}/participants",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Meeting id")),
    responses(
        (status = 200, description = "Everyone invited, including the creator", body = [Participant]),
        (status = 403, description = "Not invited to this meeting", body = ProblemDetails),
        (status = 404, description = "No such meeting", body = ProblemDetails)
    )
)]
async fn list_participants(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Participant>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    fetch_meeting(&mut conn, id).await?;
    if !is_participant(&mut conn, id, access.user_id()).await? {
        return Err(forbidden());
    }
    let participants = sqlx::query_as(
        "SELECT p.user_id, u.display_name FROM meeting_participants p \
         JOIN users u ON u.id = p.user_id WHERE p.meeting_id = $1 ORDER BY u.display_name",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(participants))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DeleteMeetingQuery {
    /// Cancels every not-yet-ended occurrence sharing this meeting's
    /// `series_id`, not just this one. Ignored (as if `false`) for a
    /// meeting that isn't part of a series.
    #[serde(default)]
    pub whole_series: bool,
}

/// Only the meeting's own creator may cancel it.
#[utoipa::path(
    delete,
    path = "/v1/meetings/{id}",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Meeting id"), DeleteMeetingQuery),
    responses(
        (status = 204, description = "Cancelled"),
        (status = 403, description = "Not this meeting's own creator", body = ProblemDetails),
        (status = 404, description = "No such meeting", body = ProblemDetails)
    )
)]
async fn delete_meeting(
    access: Access,
    Path(id): Path<Uuid>,
    Query(query): Query<DeleteMeetingQuery>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let meeting = fetch_meeting(&mut tx, id).await?;
    if meeting.created_by != access.user_id() {
        return Err(forbidden());
    }
    match (query.whole_series, meeting.series_id) {
        (true, Some(series_id)) => {
            sqlx::query("DELETE FROM meetings WHERE series_id = $1 AND ends_at >= now()")
                .bind(series_id)
                .execute(&mut *tx)
                .await?;
        }
        _ => {
            sqlx::query("DELETE FROM meetings WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "meeting.cancelled",
        "meeting",
        &id.to_string(),
        json!({ "whole_series": query.whole_series }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddParticipantBody {
    pub user_id: Uuid,
}

/// Invites one more person to an already-scheduled meeting, without
/// cancelling and recreating it. Creator only.
#[utoipa::path(
    post,
    path = "/v1/meetings/{id}/participants",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Meeting id")),
    request_body = AddParticipantBody,
    responses(
        (status = 201, description = "Invited; every current participant", body = [Participant]),
        (status = 403, description = "Not this meeting's own creator", body = ProblemDetails),
        (status = 404, description = "No such meeting", body = ProblemDetails),
        (status = 409, description = "Already invited", body = ProblemDetails),
        (status = 422, description = "No such user", body = ProblemDetails)
    )
)]
async fn add_participant(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<AddParticipantBody>,
) -> Result<(StatusCode, Json<Vec<Participant>>), ApiError> {
    let mut tx = access.db().begin().await?;
    let meeting = fetch_meeting(&mut tx, id).await?;
    if meeting.created_by != access.user_id() {
        return Err(forbidden());
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(body.user_id)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        return Err(ApiError::Unprocessable(format!(
            "No such user: {}",
            body.user_id
        )));
    }
    let inserted = sqlx::query(
        "INSERT INTO meeting_participants (meeting_id, user_id) VALUES ($1, $2) \
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(body.user_id)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Err(ApiError::Conflict("Already invited to this meeting".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "meeting.participant_added",
        "meeting",
        &id.to_string(),
        json!({ "user_id": body.user_id }),
    )
    .await?;
    let participants = sqlx::query_as(
        "SELECT p.user_id, u.display_name FROM meeting_participants p \
         JOIN users u ON u.id = p.user_id WHERE p.meeting_id = $1 ORDER BY u.display_name",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(participants)))
}

/// Removes an invitee without cancelling the meeting. Creator only; the
/// creator themself can't be removed this way -- cancel the meeting
/// instead.
#[utoipa::path(
    delete,
    path = "/v1/meetings/{id}/participants/{user_id}",
    tag = "live",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Meeting id"),
        ("user_id" = Uuid, Path, description = "Participant's user id")
    ),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Not this meeting's own creator", body = ProblemDetails),
        (status = 404, description = "No such meeting, or not invited", body = ProblemDetails),
        (status = 422, description = "Can't remove the meeting's own creator", body = ProblemDetails)
    )
)]
async fn remove_participant(
    access: Access,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let meeting = fetch_meeting(&mut tx, id).await?;
    if meeting.created_by != access.user_id() {
        return Err(forbidden());
    }
    if user_id == meeting.created_by {
        return Err(ApiError::Unprocessable(
            "The meeting's own creator can't be removed; cancel the meeting instead".into(),
        ));
    }
    let deleted =
        sqlx::query("DELETE FROM meeting_participants WHERE meeting_id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound("Not invited to this meeting".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "meeting.participant_removed",
        "meeting",
        &id.to_string(),
        json!({ "user_id": user_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct GuardianSearchQuery {
    /// Matched case-insensitively as a substring of the guardian's display name.
    pub q: String,
}

/// Searches guardians by name, to invite one to a parent-teacher meeting
/// without already knowing their user id. Open to anyone who may host a
/// meeting -- unlike `GET /v1/guardians` (exact email/phone match, gated on
/// `student.admit` for linking a sibling's parent during admission), this
/// is a plain name search for an invite list.
#[utoipa::path(
    get,
    path = "/v1/meetings/guardian-search",
    tag = "live",
    security(("bearer" = [])),
    params(GuardianSearchQuery),
    responses(
        (status = 200, description = "Matching guardians (at most 20)", body = [Participant]),
        (status = 403, description = "Not an owner, admin or teacher", body = ProblemDetails),
        (status = 422, description = "Empty search term", body = ProblemDetails)
    )
)]
async fn search_guardian(
    access: Access,
    Query(query): Query<GuardianSearchQuery>,
) -> Result<Json<Vec<Participant>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    if !caller_may_host(&mut conn, access.user_id()).await? {
        return Err(forbidden());
    }
    let term = query.q.trim();
    if term.is_empty() {
        return Err(ApiError::Unprocessable("q must not be empty".into()));
    }
    let pattern = format!(
        "%{}%",
        term.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let guardians = sqlx::query_as(
        "SELECT u.id AS user_id, u.display_name FROM guardians g \
         JOIN users u ON u.id = g.user_id \
         WHERE u.display_name ILIKE $1 ORDER BY u.display_name LIMIT 20",
    )
    .bind(pattern)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(guardians))
}

/// A Join button appears 10 minutes before start, the same window
/// `live_sessions::join_live_session` enforces -- except for the meeting's
/// own creator, who may join (and start it) at any time, including after
/// the scheduled end. No waiting room or lobby here: an invited participant
/// either is or isn't already known, so there's nothing to admit.
#[utoipa::path(
    post,
    path = "/v1/meetings/{id}/join",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Meeting id")),
    responses(
        (status = 200, description = "Ready to connect", body = JoinRoomResponse),
        (status = 403, description = "Not invited, or joining outside the meeting's window", body = ProblemDetails),
        (status = 404, description = "No such meeting", body = ProblemDetails)
    )
)]
async fn join_meeting(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<JoinRoomResponse>, ApiError> {
    let db = access.db();
    let mut conn = db.acquire().await?;
    let meeting = fetch_meeting(&mut conn, id).await?;
    let user_id = access.user_id();
    if !is_participant(&mut conn, id, user_id).await? {
        return Err(forbidden());
    }
    let is_host = meeting.created_by == user_id;
    if !is_host {
        let (too_early, too_late): (bool, bool) = sqlx::query_as(
            "SELECT now() < $1::timestamptz - interval '10 minutes', now() > $2::timestamptz",
        )
        .bind(&meeting.starts_at)
        .bind(&meeting.ends_at)
        .fetch_one(&mut *conn)
        .await?;
        if too_early {
            return Err(ApiError::Forbidden(
                "This meeting hasn't started yet".into(),
            ));
        }
        if too_late {
            return Err(ApiError::Forbidden("This meeting has ended".into()));
        }
    }

    let display_name = user_display_name(db, user_id).await?;
    let role = if is_host {
        LiveRole::Host
    } else {
        LiveRole::Speaker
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
    Ok(Json(response))
}
