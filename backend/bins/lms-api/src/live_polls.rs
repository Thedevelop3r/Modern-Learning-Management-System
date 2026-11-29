//! Live-class polls (PLAN.md §6), scoped to one
//! `live_sessions` row. A host or co-host opens a poll with 2+ options;
//! anyone who can view the section votes once (changing their mind
//! overwrites their earlier vote); tallies are visible to everyone, live
//! only in the sense that re-fetching shows the latest count -- there's no
//! push channel here, the same trade-off this phase's own `live_sessions.rs`
//! waiting room already accepted for its own polling client.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::content::can_view;
use crate::courses::section_resource;
use crate::live_sessions::{fetch_session, is_privileged};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_polls, create_poll))
        .routes(routes!(close_poll))
        .routes(routes!(vote_poll))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PollOption {
    pub text: String,
    pub votes: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Poll {
    pub id: Uuid,
    pub session_id: Uuid,
    pub question: String,
    pub is_open: bool,
    pub options: Vec<PollOption>,
    /// The caller's own choice, if they've voted.
    pub my_vote: Option<i16>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PollBody {
    #[schema(example = "Which topic next?")]
    pub question: String,
    #[schema(example = json!(["Loops", "Functions", "Recursion"]))]
    pub options: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct VoteBody {
    #[schema(example = 0)]
    pub option_index: i16,
}

fn validate_poll(body: &PollBody) -> Result<(String, Vec<String>), ApiError> {
    let question = body.question.trim();
    if question.is_empty() || question.chars().count() > 500 {
        return Err(ApiError::Unprocessable(
            "Questions must be 1–500 characters".into(),
        ));
    }
    let options: Vec<String> = body
        .options
        .iter()
        .map(|o| o.trim().to_owned())
        .filter(|o| !o.is_empty())
        .collect();
    if options.len() < 2 || options.len() > 20 {
        return Err(ApiError::Unprocessable(
            "Provide 2–20 non-blank options".into(),
        ));
    }
    Ok((question.to_owned(), options))
}

async fn fetch_poll(conn: &mut PgConnection, id: Uuid, caller: Uuid) -> Result<Poll, ApiError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        session_id: Uuid,
        question: String,
        options: serde_json::Value,
        is_open: bool,
    }
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, session_id, question, options, is_open FROM live_session_polls WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let row = row.ok_or_else(|| ApiError::NotFound("No such poll".into()))?;
    let option_texts: Vec<String> = serde_json::from_value(row.options).unwrap_or_default();
    let counts: Vec<(i16, i64)> = sqlx::query_as(
        "SELECT option_index, count(*) FROM live_session_poll_votes \
         WHERE poll_id = $1 GROUP BY option_index",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let options = option_texts
        .into_iter()
        .enumerate()
        .map(|(index, text)| PollOption {
            text,
            votes: counts
                .iter()
                .find(|(i, _)| *i as usize == index)
                .map(|(_, n)| *n)
                .unwrap_or(0),
        })
        .collect();
    let my_vote: Option<i16> = sqlx::query_scalar(
        "SELECT option_index FROM live_session_poll_votes WHERE poll_id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(caller)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(Poll {
        id: row.id,
        session_id: row.session_id,
        question: row.question,
        is_open: row.is_open,
        options,
        my_vote,
    })
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/polls",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Newest first", body = [Poll]),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn list_polls(access: Access, Path(id): Path<Uuid>) -> Result<Json<Vec<Poll>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    if !can_view(&access, &mut conn, session.section_id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM live_session_polls WHERE session_id = $1 ORDER BY created_at DESC",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut polls = Vec::with_capacity(ids.len());
    for poll_id in ids {
        polls.push(fetch_poll(&mut conn, poll_id, access.user_id()).await?);
    }
    Ok(Json(polls))
}

#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/polls",
    tag = "live",
    security(("bearer" = [])),
    request_body = PollBody,
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 201, description = "Opened", body = Poll),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails),
        (status = 422, description = "Invalid question or options", body = ProblemDetails)
    )
)]
async fn create_poll(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<PollBody>,
) -> Result<(StatusCode, Json<Poll>), ApiError> {
    let (question, options) = validate_poll(&body)?;
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(&access, &mut tx, &resource, id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    let poll_id = new_id();
    sqlx::query(
        "INSERT INTO live_session_polls (id, session_id, question, options, created_by) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(poll_id)
    .bind(id)
    .bind(&question)
    .bind(serde_json::to_value(&options).expect("options serialise"))
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    let poll = fetch_poll(&mut tx, poll_id, access.user_id()).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(poll)))
}

#[utoipa::path(
    post,
    path = "/v1/polls/{poll_id}/close",
    tag = "live",
    security(("bearer" = [])),
    params(("poll_id" = Uuid, Path, description = "Poll id")),
    responses(
        (status = 200, description = "Closed", body = Poll),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such poll", body = ProblemDetails)
    )
)]
async fn close_poll(access: Access, Path(poll_id): Path<Uuid>) -> Result<Json<Poll>, ApiError> {
    let mut tx = access.db().begin().await?;
    let session_id: Option<Uuid> =
        sqlx::query_scalar("SELECT session_id FROM live_session_polls WHERE id = $1")
            .bind(poll_id)
            .fetch_optional(&mut *tx)
            .await?;
    let session_id = session_id.ok_or_else(|| ApiError::NotFound("No such poll".into()))?;
    let session = fetch_session(&mut tx, session_id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(&access, &mut tx, &resource, session_id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    sqlx::query("UPDATE live_session_polls SET is_open = false WHERE id = $1")
        .bind(poll_id)
        .execute(&mut *tx)
        .await?;
    let poll = fetch_poll(&mut tx, poll_id, access.user_id()).await?;
    tx.commit().await?;
    Ok(Json(poll))
}

#[utoipa::path(
    post,
    path = "/v1/polls/{poll_id}/vote",
    tag = "live",
    security(("bearer" = [])),
    request_body = VoteBody,
    params(("poll_id" = Uuid, Path, description = "Poll id")),
    responses(
        (status = 200, description = "Recorded", body = Poll),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such poll", body = ProblemDetails),
        (status = 422, description = "The poll is closed, or option_index is out of range", body = ProblemDetails)
    )
)]
async fn vote_poll(
    access: Access,
    Path(poll_id): Path<Uuid>,
    Json(body): Json<VoteBody>,
) -> Result<Json<Poll>, ApiError> {
    let mut tx = access.db().begin().await?;
    #[derive(sqlx::FromRow)]
    struct Row {
        session_id: Uuid,
        is_open: bool,
        options: serde_json::Value,
    }
    let row: Option<Row> =
        sqlx::query_as("SELECT session_id, is_open, options FROM live_session_polls WHERE id = $1")
            .bind(poll_id)
            .fetch_optional(&mut *tx)
            .await?;
    let row = row.ok_or_else(|| ApiError::NotFound("No such poll".into()))?;
    let section_id = fetch_session(&mut tx, row.session_id).await?.section_id;
    if !can_view(&access, &mut tx, section_id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    if !row.is_open {
        return Err(ApiError::Unprocessable("This poll is closed".into()));
    }
    let option_count = row.options.as_array().map(|a| a.len()).unwrap_or_default();
    if body.option_index < 0 || body.option_index as usize >= option_count {
        return Err(ApiError::Unprocessable("No such option".into()));
    }
    sqlx::query(
        "INSERT INTO live_session_poll_votes (poll_id, user_id, option_index) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (poll_id, user_id) DO UPDATE SET option_index = $3, voted_at = now()",
    )
    .bind(poll_id)
    .bind(access.user_id())
    .bind(body.option_index)
    .execute(&mut *tx)
    .await?;
    let poll = fetch_poll(&mut tx, poll_id, access.user_id()).await?;
    tx.commit().await?;
    Ok(Json(poll))
}
