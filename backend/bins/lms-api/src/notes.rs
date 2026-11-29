//! Personal notes and bookmarks on lessons (PLAN.md §6).
//!
//! Both are private to the user who made them — not even a section's own
//! teacher can see a student's notes or bookmarks, so every handler here
//! checks `content::can_view` (can this user see the lesson at all?) plus,
//! for a note by its own id, row ownership — the same two-part check
//! `coursework.rs`'s own submission-download handler already uses for
//! private per-user data.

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
use crate::content;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_notes, create_note))
        .routes(routes!(update_note, delete_note))
        .routes(routes!(set_bookmark, remove_bookmark))
        .routes(routes!(my_bookmarks))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn validate_body(body: &str) -> Result<String, ApiError> {
    let body = body.trim();
    if body.is_empty() || body.chars().count() > 4000 {
        return Err(ApiError::Unprocessable(
            "Notes must be 1–4000 characters".into(),
        ));
    }
    Ok(body.to_owned())
}

fn validate_timestamp(timestamp_seconds: Option<i32>) -> Result<Option<i32>, ApiError> {
    match timestamp_seconds {
        Some(t) if t < 0 => Err(ApiError::Unprocessable(
            "timestamp_seconds can't be negative".into(),
        )),
        other => Ok(other),
    }
}

/// Whether the signed-in user can see (and so can take personal notes on)
/// the lesson's section — reuses `content.rs`'s own manager-or-enrolled
/// check rather than re-deriving it.
async fn require_lesson_visible(
    access: &Access,
    conn: &mut PgConnection,
    lesson_id: Uuid,
) -> Result<(), ApiError> {
    let (_, section_id) = content::lesson_module_and_section(conn, lesson_id).await?;
    if !content::can_view(access, conn, section_id).await? {
        return Err(forbidden());
    }
    Ok(())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LessonNote {
    pub id: Uuid,
    pub lesson_id: Uuid,
    pub body: String,
    /// A moment in a video recording this note is anchored to, in seconds;
    /// `null` for a lesson with no video, or a note not tied to one moment.
    pub timestamp_seconds: Option<i32>,
    pub created_at: String,
    pub updated_at: String,
}

macro_rules! note_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, lesson_id, body, timestamp_seconds, \
             to_json(created_at) #>> '{}' AS created_at, \
             to_json(updated_at) #>> '{}' AS updated_at \
             FROM lesson_notes ",
            $rest
        )
    };
}

#[utoipa::path(
    get,
    path = "/v1/lessons/{id}/notes",
    tag = "notes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 200, description = "The signed-in user's own notes on this lesson", body = [LessonNote]),
        (status = 403, description = "Can't view this lesson", body = ProblemDetails),
        (status = 404, description = "No such lesson", body = ProblemDetails)
    )
)]
async fn list_notes(
    access: Access,
    Path(lesson_id): Path<Uuid>,
) -> Result<Json<Vec<LessonNote>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    require_lesson_visible(&access, &mut conn, lesson_id).await?;
    let notes = sqlx::query_as(note_select!(
        "WHERE lesson_id = $1 AND user_id = $2 \
         ORDER BY timestamp_seconds NULLS LAST, created_at"
    ))
    .bind(lesson_id)
    .bind(access.user_id())
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(notes))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NoteBody {
    pub body: String,
    pub timestamp_seconds: Option<i32>,
}

#[utoipa::path(
    post,
    path = "/v1/lessons/{id}/notes",
    tag = "notes",
    security(("bearer" = [])),
    request_body = NoteBody,
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 201, description = "Created", body = LessonNote),
        (status = 403, description = "Can't view this lesson", body = ProblemDetails),
        (status = 404, description = "No such lesson", body = ProblemDetails),
        (status = 422, description = "Invalid body or timestamp", body = ProblemDetails)
    )
)]
async fn create_note(
    access: Access,
    Path(lesson_id): Path<Uuid>,
    Json(body): Json<NoteBody>,
) -> Result<(StatusCode, Json<LessonNote>), ApiError> {
    let text = validate_body(&body.body)?;
    let timestamp_seconds = validate_timestamp(body.timestamp_seconds)?;
    let mut conn = access.db().acquire().await?;
    require_lesson_visible(&access, &mut conn, lesson_id).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO lesson_notes (id, lesson_id, user_id, body, timestamp_seconds) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(lesson_id)
    .bind(access.user_id())
    .bind(&text)
    .bind(timestamp_seconds)
    .execute(&mut *conn)
    .await?;
    let note = sqlx::query_as(note_select!("WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    Ok((StatusCode::CREATED, Json(note)))
}

/// The note's own user, so a `PATCH`/`DELETE` can check ownership.
async fn note_owner(conn: &mut PgConnection, id: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT user_id FROM lesson_notes WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such note".into()))
}

#[utoipa::path(
    patch,
    path = "/v1/notes/{id}",
    tag = "notes",
    security(("bearer" = [])),
    request_body = NoteBody,
    params(("id" = Uuid, Path, description = "Note id")),
    responses(
        (status = 200, description = "Updated", body = LessonNote),
        (status = 403, description = "Not your note", body = ProblemDetails),
        (status = 404, description = "No such note", body = ProblemDetails),
        (status = 422, description = "Invalid body or timestamp", body = ProblemDetails)
    )
)]
async fn update_note(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<NoteBody>,
) -> Result<Json<LessonNote>, ApiError> {
    let text = validate_body(&body.body)?;
    let timestamp_seconds = validate_timestamp(body.timestamp_seconds)?;
    let mut conn = access.db().acquire().await?;
    if note_owner(&mut conn, id).await? != access.user_id() {
        return Err(forbidden());
    }
    sqlx::query(
        "UPDATE lesson_notes SET body = $2, timestamp_seconds = $3, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&text)
    .bind(timestamp_seconds)
    .execute(&mut *conn)
    .await?;
    let note = sqlx::query_as(note_select!("WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(Json(note))
}

#[utoipa::path(
    delete,
    path = "/v1/notes/{id}",
    tag = "notes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Note id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Not your note", body = ProblemDetails),
        (status = 404, description = "No such note", body = ProblemDetails)
    )
)]
async fn delete_note(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut conn = access.db().acquire().await?;
    if note_owner(&mut conn, id).await? != access.user_id() {
        return Err(forbidden());
    }
    sqlx::query("DELETE FROM lesson_notes WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/v1/lessons/{id}/bookmark",
    tag = "notes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 204, description = "Bookmarked (already bookmarked is a no-op)"),
        (status = 403, description = "Can't view this lesson", body = ProblemDetails),
        (status = 404, description = "No such lesson", body = ProblemDetails)
    )
)]
async fn set_bookmark(access: Access, Path(lesson_id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut conn = access.db().acquire().await?;
    require_lesson_visible(&access, &mut conn, lesson_id).await?;
    sqlx::query(
        "INSERT INTO lesson_bookmarks (lesson_id, user_id) VALUES ($1, $2) \
         ON CONFLICT (lesson_id, user_id) DO NOTHING",
    )
    .bind(lesson_id)
    .bind(access.user_id())
    .execute(&mut *conn)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/v1/lessons/{id}/bookmark",
    tag = "notes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 204, description = "Unbookmarked (not bookmarked is a no-op)"),
        (status = 403, description = "Can't view this lesson", body = ProblemDetails),
        (status = 404, description = "No such lesson", body = ProblemDetails)
    )
)]
async fn remove_bookmark(
    access: Access,
    Path(lesson_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut conn = access.db().acquire().await?;
    require_lesson_visible(&access, &mut conn, lesson_id).await?;
    sqlx::query("DELETE FROM lesson_bookmarks WHERE lesson_id = $1 AND user_id = $2")
        .bind(lesson_id)
        .bind(access.user_id())
        .execute(&mut *conn)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct BookmarkedLesson {
    pub lesson_id: Uuid,
    pub lesson_title: String,
    pub module_title: String,
    pub section_id: Uuid,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    pub bookmarked_at: String,
}

#[utoipa::path(
    get,
    path = "/v1/me/bookmarks",
    tag = "notes",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Every lesson the signed-in user has bookmarked, newest first", body = [BookmarkedLesson])
    )
)]
async fn my_bookmarks(access: Access) -> Result<Json<Vec<BookmarkedLesson>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let bookmarks = sqlx::query_as(
        "SELECT l.id AS lesson_id, l.title AS lesson_title, m.title AS module_title, \
         s.id AS section_id, s.code AS section_code, c.code AS course_code, c.title AS course_title, \
         to_json(b.created_at) #>> '{}' AS bookmarked_at \
         FROM lesson_bookmarks b \
         JOIN lessons l ON l.id = b.lesson_id \
         JOIN course_modules m ON m.id = l.module_id \
         JOIN sections s ON s.id = m.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE b.user_id = $1 \
         ORDER BY b.created_at DESC",
    )
    .bind(access.user_id())
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(bookmarks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_length_is_validated() {
        assert!(validate_body("").is_err());
        assert!(validate_body("   ").is_err());
        assert!(validate_body(&"x".repeat(4001)).is_err());
        assert_eq!(validate_body("  hi  ").expect("valid"), "hi");
        assert!(validate_body(&"x".repeat(4000)).is_ok());
    }

    #[test]
    fn timestamp_must_not_be_negative() {
        assert!(validate_timestamp(Some(-1)).is_err());
        assert_eq!(validate_timestamp(Some(0)).expect("valid"), Some(0));
        assert_eq!(validate_timestamp(None).expect("valid"), None);
    }
}
