//! Per-section Q&A discussion threads (with instructor-endorsed answers) and
//! personal student notes & bookmarks on course lessons.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::content::can_view;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_discussions, create_discussion))
        .routes(routes!(list_replies, create_reply))
        .routes(routes!(endorse_reply))
        .routes(routes!(list_my_section_notes))
        .routes(routes!(upsert_my_lesson_note))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DiscussionThread {
    pub id: Uuid,
    pub section_id: Uuid,
    pub author_user_id: Uuid,
    pub author_name: String,
    pub title: String,
    pub body: String,
    pub resolved: bool,
    pub reply_count: i64,
    pub created_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateDiscussionBody {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DiscussionReply {
    pub id: Uuid,
    pub discussion_id: Uuid,
    pub author_user_id: Uuid,
    pub author_name: String,
    pub body: String,
    pub endorsed: bool,
    pub created_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateReplyBody {
    pub body: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LessonNote {
    pub lesson_id: Uuid,
    pub note: String,
    pub bookmarked: bool,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpsertLessonNoteBody {
    pub note: String,
    pub bookmarked: bool,
}

#[utoipa::path(
    get,
    path = "/v1/sections/{id}/discussions",
    tag = "discussions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Section Q&A threads", body = [DiscussionThread]),
        (status = 403, description = "Not enrolled or authorised for this section", body = ProblemDetails)
    )
)]
async fn list_discussions(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<DiscussionThread>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    if !can_view(&access, &mut conn, section_id).await? {
        return Err(ApiError::Forbidden("You cannot view this section".into()));
    }
    let rows: Vec<DiscussionThread> = sqlx::query_as(
        "SELECT d.id, d.section_id, d.author_user_id, u.display_name AS author_name, \
                d.title, d.body, d.resolved, \
                (SELECT COUNT(*) FROM section_discussion_replies r WHERE r.discussion_id = d.id) AS reply_count, \
                to_char(d.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM section_discussions d \
         JOIN users u ON u.id = d.author_user_id \
         WHERE d.section_id = $1 \
         ORDER BY d.created_at DESC \
         LIMIT 100",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/discussions",
    tag = "discussions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    request_body = CreateDiscussionBody,
    responses(
        (status = 201, description = "Discussion thread created", body = DiscussionThread),
        (status = 403, description = "Not enrolled or authorised for this section", body = ProblemDetails),
        (status = 422, description = "Invalid title or body", body = ProblemDetails)
    )
)]
async fn create_discussion(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<CreateDiscussionBody>,
) -> Result<(StatusCode, Json<DiscussionThread>), ApiError> {
    let title = body.title.trim();
    let content = body.body.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "title must be 1–200 characters".into(),
        ));
    }
    if content.is_empty() || content.chars().count() > 5000 {
        return Err(ApiError::Unprocessable(
            "body must be 1–5000 characters".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    if !can_view(&access, &mut tx, section_id).await? {
        return Err(ApiError::Forbidden("You cannot post in this section".into()));
    }
    let id = new_id();
    sqlx::query(
        "INSERT INTO section_discussions (id, section_id, author_user_id, title, body) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(section_id)
    .bind(access.user_id())
    .bind(title)
    .bind(content)
    .execute(&mut *tx)
    .await?;

    let row: DiscussionThread = sqlx::query_as(
        "SELECT d.id, d.section_id, d.author_user_id, u.display_name AS author_name, \
                d.title, d.body, d.resolved, 0::bigint AS reply_count, \
                to_char(d.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM section_discussions d \
         JOIN users u ON u.id = d.author_user_id \
         WHERE d.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    get,
    path = "/v1/discussions/{id}/replies",
    tag = "discussions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Discussion thread id")),
    responses(
        (status = 200, description = "Thread replies", body = [DiscussionReply]),
        (status = 403, description = "Not authorised for this section", body = ProblemDetails),
        (status = 404, description = "Discussion not found", body = ProblemDetails)
    )
)]
async fn list_replies(
    access: Access,
    Path(discussion_id): Path<Uuid>,
) -> Result<Json<Vec<DiscussionReply>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let section_id: Option<Uuid> =
        sqlx::query_scalar("SELECT section_id FROM section_discussions WHERE id = $1")
            .bind(discussion_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some(section_id) = section_id else {
        return Err(ApiError::NotFound("Discussion not found".into()));
    };
    if !can_view(&access, &mut conn, section_id).await? {
        return Err(ApiError::Forbidden("You cannot view this section".into()));
    }
    let rows: Vec<DiscussionReply> = sqlx::query_as(
        "SELECT r.id, r.discussion_id, r.author_user_id, u.display_name AS author_name, \
                r.body, r.endorsed, \
                to_char(r.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM section_discussion_replies r \
         JOIN users u ON u.id = r.author_user_id \
         WHERE r.discussion_id = $1 \
         ORDER BY r.endorsed DESC, r.created_at ASC",
    )
    .bind(discussion_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/v1/discussions/{id}/replies",
    tag = "discussions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Discussion thread id")),
    request_body = CreateReplyBody,
    responses(
        (status = 201, description = "Reply created", body = DiscussionReply),
        (status = 403, description = "Not authorised for this section", body = ProblemDetails),
        (status = 404, description = "Discussion not found", body = ProblemDetails),
        (status = 422, description = "Invalid reply body", body = ProblemDetails)
    )
)]
async fn create_reply(
    access: Access,
    Path(discussion_id): Path<Uuid>,
    Json(body): Json<CreateReplyBody>,
) -> Result<(StatusCode, Json<DiscussionReply>), ApiError> {
    let content = body.body.trim();
    if content.is_empty() || content.chars().count() > 5000 {
        return Err(ApiError::Unprocessable(
            "body must be 1–5000 characters".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let section_id: Option<Uuid> =
        sqlx::query_scalar("SELECT section_id FROM section_discussions WHERE id = $1")
            .bind(discussion_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(section_id) = section_id else {
        return Err(ApiError::NotFound("Discussion not found".into()));
    };
    if !can_view(&access, &mut tx, section_id).await? {
        return Err(ApiError::Forbidden("You cannot reply in this section".into()));
    }
    let id = new_id();
    sqlx::query(
        "INSERT INTO section_discussion_replies (id, discussion_id, author_user_id, body) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(discussion_id)
    .bind(access.user_id())
    .bind(content)
    .execute(&mut *tx)
    .await?;

    let row: DiscussionReply = sqlx::query_as(
        "SELECT r.id, r.discussion_id, r.author_user_id, u.display_name AS author_name, \
                r.body, r.endorsed, \
                to_char(r.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM section_discussion_replies r \
         JOIN users u ON u.id = r.author_user_id \
         WHERE r.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    post,
    path = "/v1/discussions/replies/{id}/endorse",
    tag = "discussions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Reply id")),
    responses(
        (status = 200, description = "Reply endorsed and thread marked resolved", body = DiscussionReply),
        (status = 403, description = "Missing permission to endorse answers", body = ProblemDetails),
        (status = 404, description = "Reply not found", body = ProblemDetails)
    )
)]
async fn endorse_reply(
    access: Access,
    Path(reply_id): Path<Uuid>,
) -> Result<Json<DiscussionReply>, ApiError> {
    if !access.allows(keys::COURSE_CONTENT_MANAGE, &Resource::ORGANIZATION)
        && !access.allows(keys::ORG_STRUCTURE_MANAGE, &Resource::ORGANIZATION)
    {
        return Err(ApiError::Forbidden(
            "Only instructors or administrators can endorse answers".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let disc_id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE section_discussion_replies SET endorsed = true WHERE id = $1 RETURNING discussion_id",
    )
    .bind(reply_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(disc_id) = disc_id else {
        return Err(ApiError::NotFound("Reply not found".into()));
    };
    sqlx::query("UPDATE section_discussions SET resolved = true WHERE id = $1")
        .bind(disc_id)
        .execute(&mut *tx)
        .await?;

    let row: DiscussionReply = sqlx::query_as(
        "SELECT r.id, r.discussion_id, r.author_user_id, u.display_name AS author_name, \
                r.body, r.endorsed, \
                to_char(r.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM section_discussion_replies r \
         JOIN users u ON u.id = r.author_user_id \
         WHERE r.id = $1",
    )
    .bind(reply_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(row))
}

#[utoipa::path(
    get,
    path = "/v1/sections/{id}/my-notes",
    tag = "discussions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses((status = 200, description = "Caller's lesson notes and bookmarks in this section", body = [LessonNote]))
)]
async fn list_my_section_notes(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<LessonNote>>, ApiError> {
    let rows: Vec<LessonNote> = sqlx::query_as(
        "SELECT n.lesson_id, n.note, n.bookmarked, \
                to_char(n.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at \
         FROM student_lesson_notes n \
         JOIN lessons l ON l.id = n.lesson_id \
         JOIN modules m ON m.id = l.module_id \
         WHERE n.user_id = $1 AND m.section_id = $2",
    )
    .bind(access.user_id())
    .bind(section_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    put,
    path = "/v1/lessons/{id}/my-note",
    tag = "discussions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    request_body = UpsertLessonNoteBody,
    responses(
        (status = 200, description = "Note saved", body = LessonNote),
        (status = 404, description = "Lesson not found", body = ProblemDetails),
        (status = 422, description = "Note too long", body = ProblemDetails)
    )
)]
async fn upsert_my_lesson_note(
    access: Access,
    Path(lesson_id): Path<Uuid>,
    Json(body): Json<UpsertLessonNoteBody>,
) -> Result<Json<LessonNote>, ApiError> {
    if body.note.chars().count() > 10_000 {
        return Err(ApiError::Unprocessable(
            "note must be at most 10000 characters".into(),
        ));
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM lessons WHERE id = $1)")
        .bind(lesson_id)
        .fetch_one(access.db())
        .await?;
    if !exists {
        return Err(ApiError::NotFound("Lesson not found".into()));
    }
    let row: LessonNote = sqlx::query_as(
        "INSERT INTO student_lesson_notes (user_id, lesson_id, note, bookmarked, updated_at) \
         VALUES ($1, $2, $3, $4, now()) \
         ON CONFLICT (user_id, lesson_id) DO UPDATE SET \
            note = EXCLUDED.note, \
            bookmarked = EXCLUDED.bookmarked, \
            updated_at = now() \
         RETURNING lesson_id, note, bookmarked, \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at",
    )
    .bind(access.user_id())
    .bind(lesson_id)
    .bind(&body.note)
    .bind(body.bookmarked)
    .fetch_one(access.db())
    .await?;
    Ok(Json(row))
}
