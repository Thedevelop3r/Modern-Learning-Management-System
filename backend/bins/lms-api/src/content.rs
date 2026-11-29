//! Course content: modules of lessons (PLAN.md §6 — rich text,
//! links and files; video transcoding/HLS is a later addition).
//!
//! Attaches to the section, like enrolment, the timetable and attendance
//! (see the migration's comment), so a section's own teacher manages it
//! with `course.content.manage` without a department-wide grant. Files are
//! uploaded and downloaded directly against the tenant's bucket via
//! short-lived presigned URLs (PLAN.md §5); no bytes pass through this
//! API, and nothing here verifies an upload actually landed (no confirm
//! step, no virus scan yet — known gaps, see PROGRESS.md).

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::courses::section_resource;
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_content))
        .routes(routes!(create_module))
        .routes(routes!(update_module, delete_module))
        .routes(routes!(create_lesson))
        .routes(routes!(update_lesson, delete_lesson))
        .routes(routes!(download_lesson))
        .routes(routes!(lesson_hls))
        .routes(routes!(playback_manifest))
        .routes(routes!(playback_segment))
        .routes(routes!(complete_lesson))
}

/// `bins/workers`' video-transcode job kind -- kept here, not in
/// `mlms-jobs` itself, the same way every other job kind constant lives
/// with its own scheduler rather than in the generic queue crate.
pub(crate) const VIDEO_TRANSCODE: &str = "video_transcode";

/// Upload URLs are valid for this long.
const UPLOAD_URL_TTL: Duration = Duration::from_secs(15 * 60);
/// Download URLs are valid for this long.
const DOWNLOAD_URL_TTL: Duration = Duration::from_secs(5 * 60);
/// Files larger than this are refused.
const MAX_FILE_BYTES: i64 = 500 * 1024 * 1024;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Module {
    pub id: Uuid,
    pub section_id: Uuid,
    pub title: String,
    pub position: i32,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Lesson {
    pub id: Uuid,
    pub module_id: Uuid,
    pub title: String,
    /// `text`, `link` or `file`.
    pub kind: String,
    /// The rich-text body for `text`, or the URL for `link`.
    pub body: Option<String>,
    pub file_name: Option<String>,
    pub file_size: Option<i64>,
    pub content_type: Option<String>,
    pub position: i32,
    pub published: bool,
    /// `YYYY-MM-DD`; unavailable to non-managers before this date even if
    /// published. `null` means available as soon as it's published.
    pub available_from: Option<String>,
    /// Another lesson in the same section that must be completed first --
    /// `null` means no prerequisite.
    pub prerequisite_lesson_id: Option<Uuid>,
    /// Whether the caller themselves has marked this lesson complete.
    /// Always `false` on a create/update response (a manager editing a
    /// lesson hasn't completed it by doing so); only `list_content`
    /// computes this for real, from the caller's own completions.
    pub completed: bool,
}

/// `SELECT` for [`Lesson`] followed by the given clause. Always yields
/// `completed: false`; callers that need a real value (`list_content`)
/// overwrite it after the query.
macro_rules! lesson_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, module_id, title, kind, body, file_name, file_size, \
             content_type, position, published, \
             to_char(available_from, 'YYYY-MM-DD') AS available_from, \
             prerequisite_lesson_id, false AS completed FROM lessons ",
            $rest
        )
    };
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModuleWithLessons {
    #[serde(flatten)]
    pub module: Module,
    pub lessons: Vec<Lesson>,
}

/// The section a module or lesson sits in, and whether it's published.
async fn module_section(conn: &mut PgConnection, module_id: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT section_id FROM course_modules WHERE id = $1")
        .bind(module_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such module".into()))
}

pub(crate) async fn lesson_module_and_section(
    conn: &mut PgConnection,
    lesson_id: Uuid,
) -> Result<(Uuid, Uuid), ApiError> {
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.module_id, m.section_id FROM lessons l \
         JOIN course_modules m ON m.id = l.module_id WHERE l.id = $1",
    )
    .bind(lesson_id)
    .fetch_optional(&mut *conn)
    .await?;
    row.ok_or_else(|| ApiError::NotFound("No such lesson".into()))
}

/// Requires `course.content.manage` for the section; returns its resource.
async fn require_manage(
    access: &Access,
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<Resource, ApiError> {
    let resource = section_resource(conn, section_id).await?;
    access.require(keys::COURSE_CONTENT_MANAGE, &resource)?;
    Ok(resource)
}

/// Managers see everything; anyone else needs an active enrolment.
pub(crate) async fn can_view(
    access: &Access,
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<bool, ApiError> {
    let resource = section_resource(conn, section_id).await?;
    if access.allows(keys::COURSE_CONTENT_MANAGE, &resource)
        || access.allows(keys::ORG_STRUCTURE_VIEW, &resource)
    {
        return Ok(true);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM enrollments \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
    )
    .bind(section_id)
    .bind(access.user_id())
    .fetch_one(&mut *conn)
    .await?)
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn storage_key(section_id: Uuid, lesson_id: Uuid, file_name: &str) -> String {
    let safe_name = crate::storage::safe_file_name(file_name);
    format!("sections/{section_id}/content/{lesson_id}/{safe_name}")
}

fn normalise_title(title: &str) -> Result<String, ApiError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    Ok(title.to_owned())
}

/// A section's modules and their lessons, in order. Unpublished lessons are
/// omitted for viewers who can't manage content.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/content",
    tag = "content",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Modules with lessons", body = [ModuleWithLessons]),
        (status = 403, description = "Not enrolled and missing course.content.manage or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_content(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<ModuleWithLessons>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let manages = access.allows(keys::COURSE_CONTENT_MANAGE, &resource);
    if !manages && !can_view(&access, &mut conn, section_id).await? {
        return Err(forbidden());
    }
    let modules: Vec<Module> = sqlx::query_as(
        "SELECT id, section_id, title, position FROM course_modules \
         WHERE section_id = $1 ORDER BY position, created_at",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut result = Vec::with_capacity(modules.len());
    for module in modules {
        // Unlike `lesson_select!`'s shared shape, this one computes a real
        // `completed` flag (the caller's own row in `lesson_completions`,
        // if any) and, for non-managers, also gates on the prerequisite
        // lesson being in that same set -- the same "just don't show it
        // yet" treatment `available_from` already gets, extended to a
        // dependency rather than only a date.
        let lessons: Vec<Lesson> = sqlx::query_as(
            "SELECT id, module_id, title, kind, body, file_name, file_size, \
             content_type, position, published, \
             to_char(available_from, 'YYYY-MM-DD') AS available_from, \
             prerequisite_lesson_id, \
             EXISTS (SELECT 1 FROM lesson_completions lc2 \
                     WHERE lc2.lesson_id = lessons.id AND lc2.student_user_id = $3) AS completed \
             FROM lessons \
             WHERE module_id = $1 \
               AND ($2 OR (published AND (available_from IS NULL OR available_from <= current_date) \
                 AND (prerequisite_lesson_id IS NULL \
                      OR EXISTS (SELECT 1 FROM lesson_completions lc \
                                 WHERE lc.lesson_id = lessons.prerequisite_lesson_id \
                                   AND lc.student_user_id = $3)))) \
             ORDER BY position, created_at",
        )
        .bind(module.id)
        .bind(manages)
        .bind(access.user_id())
        .fetch_all(&mut *conn)
        .await?;
        result.push(ModuleWithLessons { module, lessons });
    }
    Ok(Json(result))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ModuleBody {
    pub title: String,
    /// Defaults to the end of the list.
    pub position: Option<i32>,
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/modules",
    tag = "content",
    security(("bearer" = [])),
    request_body = ModuleBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Created", body = Module),
        (status = 403, description = "Missing course.content.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid title", body = ProblemDetails)
    )
)]
async fn create_module(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<ModuleBody>,
) -> Result<(StatusCode, Json<Module>), ApiError> {
    let title = normalise_title(&body.title)?;
    let mut tx = access.db().begin().await?;
    require_manage(&access, &mut tx, section_id).await?;
    let position = match body.position {
        Some(position) => position,
        None => {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM course_modules WHERE section_id = $1",
            )
            .bind(section_id)
            .fetch_one(&mut *tx)
            .await? as i32
        }
    };
    let module = Module {
        id: new_id(),
        section_id,
        title,
        position,
    };
    sqlx::query(
        "INSERT INTO course_modules (id, section_id, title, position) VALUES ($1, $2, $3, $4)",
    )
    .bind(module.id)
    .bind(module.section_id)
    .bind(&module.title)
    .bind(module.position)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "content_module.created",
        "course_module",
        &module.id.to_string(),
        json!({ "section_id": section_id, "title": module.title }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(module)))
}

#[utoipa::path(
    patch,
    path = "/v1/modules/{id}",
    tag = "content",
    security(("bearer" = [])),
    request_body = ModuleBody,
    params(("id" = Uuid, Path, description = "Module id")),
    responses(
        (status = 200, description = "Updated", body = Module),
        (status = 403, description = "Missing course.content.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such module", body = ProblemDetails),
        (status = 422, description = "Invalid title", body = ProblemDetails)
    )
)]
async fn update_module(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<ModuleBody>,
) -> Result<Json<Module>, ApiError> {
    let title = normalise_title(&body.title)?;
    let mut tx = access.db().begin().await?;
    let section_id = module_section(&mut tx, id).await?;
    require_manage(&access, &mut tx, section_id).await?;
    let position = match body.position {
        Some(position) => position,
        None => sqlx::query_scalar::<_, Option<i32>>(
            "SELECT position FROM course_modules WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?
        .unwrap_or_default(),
    };
    sqlx::query(
        "UPDATE course_modules SET title = $2, position = $3, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(position)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "content_module.updated",
        "course_module",
        &id.to_string(),
        json!({ "title": title, "position": position }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(Module {
        id,
        section_id,
        title,
        position,
    }))
}

#[utoipa::path(
    delete,
    path = "/v1/modules/{id}",
    tag = "content",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Module id")),
    responses(
        (status = 204, description = "Deleted, with its lessons and their files"),
        (status = 403, description = "Missing course.content.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such module", body = ProblemDetails)
    )
)]
async fn delete_module(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let section_id = module_section(&mut tx, id).await?;
    require_manage(&access, &mut tx, section_id).await?;
    let files: Vec<String> = sqlx::query_scalar(
        "SELECT storage_key FROM lessons WHERE module_id = $1 AND storage_key IS NOT NULL",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM course_modules WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "content_module.deleted",
        "course_module",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    let bucket_name = crate::storage::bucket_name(&state, &access);
    for key in files {
        if let Err(err) = mlms_storage::delete_object(&state.storage, &bucket_name, &key).await {
            tracing::warn!(error = %err, key, "leaving an orphaned object after deleting its lesson");
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LessonBody {
    pub title: String,
    /// `text`, `link` or `file`.
    pub kind: String,
    /// Required for `text` (the body) and `link` (the URL); ignored for `file`.
    pub body: Option<String>,
    /// Required for `file`.
    pub file_name: Option<String>,
    /// Required for `file`; refused above 500 MB.
    pub file_size: Option<i64>,
    /// Required for `file`.
    pub content_type: Option<String>,
    pub position: Option<i32>,
    #[serde(default = "default_true")]
    pub published: bool,
    /// `YYYY-MM-DD`. Omit for available as soon as it's published.
    pub available_from: Option<String>,
    /// Another lesson in the same section that must be completed first.
    pub prerequisite_lesson_id: Option<Uuid>,
}

fn default_true() -> bool {
    true
}

fn normalise_available_from(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(date) = value.map(str::trim).filter(|d| !d.is_empty()) else {
        return Ok(None);
    };
    if crate::students::is_calendar_date(date) {
        Ok(Some(date.to_owned()))
    } else {
        Err(ApiError::Unprocessable(
            "available_from uses YYYY-MM-DD".into(),
        ))
    }
}

/// Validates a lesson's own optional prerequisite: it must be another
/// lesson in the same section, not itself, and its own prerequisite chain
/// must never lead back to `lesson_id` (a cycle would leave every lesson
/// in it permanently unreachable).
async fn validate_prerequisite(
    conn: &mut PgConnection,
    section_id: Uuid,
    lesson_id: Option<Uuid>,
    prerequisite_lesson_id: Option<Uuid>,
) -> Result<Option<Uuid>, ApiError> {
    let Some(prerequisite_id) = prerequisite_lesson_id else {
        return Ok(None);
    };
    if Some(prerequisite_id) == lesson_id {
        return Err(ApiError::Unprocessable(
            "A lesson can't be its own prerequisite".into(),
        ));
    }
    let prerequisite_section: Option<Uuid> = sqlx::query_scalar(
        "SELECT m.section_id FROM lessons l \
         JOIN course_modules m ON m.id = l.module_id WHERE l.id = $1",
    )
    .bind(prerequisite_id)
    .fetch_optional(&mut *conn)
    .await?;
    if prerequisite_section != Some(section_id) {
        return Err(ApiError::NotFound("No such lesson in this section".into()));
    }
    let mut current = Some(prerequisite_id);
    for _ in 0..50 {
        let Some(id) = current else { break };
        if Some(id) == lesson_id {
            return Err(ApiError::Unprocessable(
                "Lessons can't have a circular prerequisite chain".into(),
            ));
        }
        current = sqlx::query_scalar("SELECT prerequisite_lesson_id FROM lessons WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?
            .flatten();
    }
    Ok(Some(prerequisite_id))
}

enum ValidLesson {
    Text {
        body: String,
    },
    Link {
        url: String,
    },
    File {
        file_name: String,
        file_size: i64,
        content_type: String,
    },
}

fn validate_lesson(body: &LessonBody) -> Result<(String, ValidLesson), ApiError> {
    let title = normalise_title(&body.title)?;
    let content = match body.kind.as_str() {
        "text" => {
            let text = body
                .body
                .as_deref()
                .map(str::trim)
                .filter(|b| !b.is_empty())
                .ok_or_else(|| ApiError::Unprocessable("Text lessons need a body".into()))?;
            ValidLesson::Text {
                body: text.to_owned(),
            }
        }
        "link" => {
            let url = body
                .body
                .as_deref()
                .map(str::trim)
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                .ok_or_else(|| {
                    ApiError::Unprocessable("Link lessons need an http(s) URL".into())
                })?;
            ValidLesson::Link {
                url: url.to_owned(),
            }
        }
        "file" => {
            let file_name = body
                .file_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty() && n.chars().count() <= 255)
                .ok_or_else(|| ApiError::Unprocessable("File lessons need a file_name".into()))?;
            let content_type = body
                .content_type
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| {
                    ApiError::Unprocessable("File lessons need a content_type".into())
                })?;
            let file_size = body
                .file_size
                .filter(|size| (0..=MAX_FILE_BYTES).contains(size))
                .ok_or_else(|| {
                    ApiError::Unprocessable(format!("file_size must be 0–{MAX_FILE_BYTES} bytes"))
                })?;
            ValidLesson::File {
                file_name: file_name.to_owned(),
                file_size,
                content_type: content_type.to_owned(),
            }
        }
        other => {
            return Err(ApiError::Unprocessable(format!(
                "Unknown lesson kind: {other}"
            )));
        }
    };
    Ok((title, content))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LessonCreated {
    #[serde(flatten)]
    pub lesson: Lesson,
    /// Present only for a `file` lesson: `PUT` the bytes here directly.
    pub upload_url: Option<String>,
}

#[utoipa::path(
    post,
    path = "/v1/modules/{id}/lessons",
    tag = "content",
    security(("bearer" = [])),
    request_body = LessonBody,
    params(("id" = Uuid, Path, description = "Module id")),
    responses(
        (status = 201, description = "Created", body = LessonCreated),
        (status = 403, description = "Missing course.content.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such module", body = ProblemDetails),
        (status = 422, description = "Invalid title, kind or content", body = ProblemDetails)
    )
)]
async fn create_lesson(
    State(state): State<AppState>,
    access: Access,
    Path(module_id): Path<Uuid>,
    Json(body): Json<LessonBody>,
) -> Result<(StatusCode, Json<LessonCreated>), ApiError> {
    let (title, content) = validate_lesson(&body)?;
    let available_from = normalise_available_from(body.available_from.as_deref())?;
    let mut tx = access.db().begin().await?;
    let section_id = module_section(&mut tx, module_id).await?;
    require_manage(&access, &mut tx, section_id).await?;
    let prerequisite_lesson_id =
        validate_prerequisite(&mut tx, section_id, None, body.prerequisite_lesson_id).await?;
    let position = match body.position {
        Some(position) => position,
        None => {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM lessons WHERE module_id = $1")
                .bind(module_id)
                .fetch_one(&mut *tx)
                .await? as i32
        }
    };
    let id = new_id();
    // The stored body is the text/link content for those kinds; a file
    // lesson stores its object key there instead and shows no body back.
    struct Columns {
        kind: &'static str,
        body: Option<String>,
        file_name: Option<String>,
        file_size: Option<i64>,
        content_type: Option<String>,
        shown_body: Option<String>,
        upload_url: Option<String>,
    }
    let columns = match &content {
        ValidLesson::Text { body } => Columns {
            kind: "text",
            body: Some(body.clone()),
            file_name: None,
            file_size: None,
            content_type: None,
            shown_body: Some(body.clone()),
            upload_url: None,
        },
        ValidLesson::Link { url } => Columns {
            kind: "link",
            body: Some(url.clone()),
            file_name: None,
            file_size: None,
            content_type: None,
            shown_body: Some(url.clone()),
            upload_url: None,
        },
        ValidLesson::File {
            file_name,
            file_size,
            content_type,
        } => {
            let key = storage_key(section_id, id, file_name);
            let bucket_name = crate::storage::bucket_name(&state, &access);
            let url = mlms_storage::presign_upload(
                &state.storage,
                &bucket_name,
                &key,
                content_type,
                UPLOAD_URL_TTL,
            )
            .await
            .map_err(ApiError::Internal)?;
            Columns {
                kind: "file",
                body: Some(key),
                file_name: Some(file_name.clone()),
                file_size: Some(*file_size),
                content_type: Some(content_type.clone()),
                shown_body: None,
                upload_url: Some(url),
            }
        }
    };
    let is_file = columns.kind == "file";
    sqlx::query(
        "INSERT INTO lessons \
         (id, module_id, title, kind, body, storage_key, file_name, file_size, content_type, position, published, available_from, prerequisite_lesson_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::date, $13)",
    )
    .bind(id)
    .bind(module_id)
    .bind(&title)
    .bind(columns.kind)
    .bind(if is_file { None } else { columns.body.as_deref() })
    .bind(if is_file { columns.body.as_deref() } else { None })
    .bind(&columns.file_name)
    .bind(columns.file_size)
    .bind(&columns.content_type)
    .bind(position)
    .bind(body.published)
    .bind(&available_from)
    .bind(prerequisite_lesson_id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "lesson.created",
        "lesson",
        &id.to_string(),
        json!({ "module_id": module_id, "title": title, "kind": columns.kind }),
    )
    .await?;
    // Video transcoding to HLS for uploaded recorded lectures: a `file` lesson whose content type
    // says it's a video gets a `pending` row now, atomically with the
    // lesson itself, so `GET /v1/lessons/{id}/hls` has something to report
    // even before the client's own presigned upload (or the transcode
    // job) has actually run.
    let is_video = columns
        .content_type
        .as_deref()
        .is_some_and(|content_type| content_type.starts_with("video/"));
    if is_video {
        sqlx::query("INSERT INTO lesson_video_transcodes (id, lesson_id) VALUES ($1, $2)")
            .bind(new_id())
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if is_video {
        // Best-effort: a failure here just means the transcode never
        // starts (the lesson's own upload already succeeded) -- matches
        // every other post-commit side effect in this codebase (push,
        // email) that never blocks the response over it.
        if let Err(err) = mlms_jobs::enqueue(
            access.db(),
            VIDEO_TRANSCODE,
            json!({ "lesson_id": id }),
            Some(&id.to_string()),
        )
        .await
        {
            tracing::warn!(lesson_id = %id, error = %err, "enqueueing video transcode failed");
        }
    }
    Ok((
        StatusCode::CREATED,
        Json(LessonCreated {
            lesson: Lesson {
                id,
                module_id,
                title,
                kind: columns.kind.to_owned(),
                body: columns.shown_body,
                file_name: columns.file_name,
                file_size: columns.file_size,
                content_type: columns.content_type,
                position,
                published: body.published,
                available_from,
                prerequisite_lesson_id,
                completed: false,
            },
            upload_url: columns.upload_url,
        }),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LessonUpdateBody {
    pub title: String,
    /// For `text`/`link` lessons only; ignored for `file`.
    pub body: Option<String>,
    pub position: Option<i32>,
    pub published: bool,
    /// `YYYY-MM-DD`. Omit for available as soon as it's published.
    pub available_from: Option<String>,
    /// Another lesson in the same section that must be completed first.
    pub prerequisite_lesson_id: Option<Uuid>,
}

#[utoipa::path(
    patch,
    path = "/v1/lessons/{id}",
    tag = "content",
    security(("bearer" = [])),
    request_body = LessonUpdateBody,
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 200, description = "Updated", body = Lesson),
        (status = 403, description = "Missing course.content.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such lesson", body = ProblemDetails),
        (status = 422, description = "Invalid title or body", body = ProblemDetails)
    )
)]
async fn update_lesson(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<LessonUpdateBody>,
) -> Result<Json<Lesson>, ApiError> {
    let title = normalise_title(&body.title)?;
    let available_from = normalise_available_from(body.available_from.as_deref())?;
    let mut tx = access.db().begin().await?;
    let (_, section_id) = lesson_module_and_section(&mut tx, id).await?;
    require_manage(&access, &mut tx, section_id).await?;
    let prerequisite_lesson_id =
        validate_prerequisite(&mut tx, section_id, Some(id), body.prerequisite_lesson_id).await?;
    let kind: String = sqlx::query_scalar("SELECT kind FROM lessons WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let new_body = if kind == "file" {
        None
    } else {
        let text = body
            .body
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
            .ok_or_else(|| ApiError::Unprocessable("This lesson needs a body".into()))?;
        Some(text.to_owned())
    };
    let position = match body.position {
        Some(position) => position,
        None => sqlx::query_scalar::<_, Option<i32>>("SELECT position FROM lessons WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?
            .unwrap_or_default(),
    };
    if kind != "file" {
        sqlx::query(
            "UPDATE lessons SET title = $2, body = $3, position = $4, published = $5, \
             available_from = $6::date, prerequisite_lesson_id = $7, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(&title)
        .bind(&new_body)
        .bind(position)
        .bind(body.published)
        .bind(&available_from)
        .bind(prerequisite_lesson_id)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            "UPDATE lessons SET title = $2, position = $3, published = $4, \
             available_from = $5::date, prerequisite_lesson_id = $6, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(&title)
        .bind(position)
        .bind(body.published)
        .bind(&available_from)
        .bind(prerequisite_lesson_id)
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "lesson.updated",
        "lesson",
        &id.to_string(),
        json!({ "title": title, "published": body.published }),
    )
    .await?;
    let lesson = sqlx::query_as(lesson_select!("WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(lesson))
}

#[utoipa::path(
    delete,
    path = "/v1/lessons/{id}",
    tag = "content",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 204, description = "Deleted, with its file if any"),
        (status = 403, description = "Missing course.content.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such lesson", body = ProblemDetails)
    )
)]
async fn delete_lesson(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let (_, section_id) = lesson_module_and_section(&mut tx, id).await?;
    require_manage(&access, &mut tx, section_id).await?;
    let storage_key: Option<String> =
        sqlx::query_scalar("SELECT storage_key FROM lessons WHERE id = $1 AND kind = 'file'")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    sqlx::query("DELETE FROM lessons WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "lesson.deleted",
        "lesson",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    if let Some(key) = storage_key {
        let bucket_name = crate::storage::bucket_name(&state, &access);
        if let Err(err) = mlms_storage::delete_object(&state.storage, &bucket_name, &key).await {
            tracing::warn!(error = %err, key, "leaving an orphaned object after deleting its lesson");
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DownloadUrl {
    pub url: String,
    pub expires_in: u64,
}

/// A short-lived URL to download a `file` lesson's object.
#[utoipa::path(
    get,
    path = "/v1/lessons/{id}/download",
    tag = "content",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 200, description = "Download URL", body = DownloadUrl),
        (status = 403, description = "Not enrolled and missing course.content.manage or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such lesson, or it isn't a file", body = ProblemDetails)
    )
)]
async fn download_lesson(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<DownloadUrl>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let (_, section_id) = lesson_module_and_section(&mut conn, id).await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let manages = access.allows(keys::COURSE_CONTENT_MANAGE, &resource);
    if !manages && !can_view(&access, &mut conn, section_id).await? {
        return Err(forbidden());
    }
    let row: Option<(String, bool, bool)> = sqlx::query_as(
        "SELECT storage_key, published, \
         ((available_from IS NULL OR available_from <= current_date) \
          AND (prerequisite_lesson_id IS NULL \
               OR EXISTS (SELECT 1 FROM lesson_completions lc \
                          WHERE lc.lesson_id = lessons.prerequisite_lesson_id \
                            AND lc.student_user_id = $2))) AS available \
         FROM lessons WHERE id = $1 AND kind = 'file'",
    )
    .bind(id)
    .bind(access.user_id())
    .fetch_optional(&mut *conn)
    .await?;
    let (key, published, available) =
        row.ok_or_else(|| ApiError::NotFound("No such lesson, or it isn't a file".into()))?;
    if (!published || !available) && !manages {
        return Err(ApiError::NotFound(
            "No such lesson, or it isn't a file".into(),
        ));
    }
    let bucket_name = crate::storage::bucket_name(&state, &access);
    let url = mlms_storage::presign_download(&state.storage, &bucket_name, &key, DOWNLOAD_URL_TTL)
        .await
        .map_err(ApiError::Internal)?;
    Ok(Json(DownloadUrl {
        url,
        expires_in: DOWNLOAD_URL_TTL.as_secs(),
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LessonHlsStatus {
    /// `pending` (never a video, or the transcode hasn't finished yet),
    /// `ready` or `failed`.
    pub status: String,
    /// Present only once `status` is `ready`: a short-lived URL to the HLS
    /// manifest (`.m3u8`); hand this straight to an HLS-capable player.
    pub manifest_url: Option<String>,
    /// Present only once `status` is `failed`.
    pub error: Option<String>,
}

/// A `file` lesson's video-transcode status. `404` for a lesson
/// that was never a video upload in the first place -- distinct from
/// `pending`, which means it was, and transcoding just hasn't finished
/// (or been attempted -- see `bins/workers`' own doc comment for when that
/// might never happen in a deployment with no `ffmpeg` configured).
#[utoipa::path(
    get,
    path = "/v1/lessons/{id}/hls",
    tag = "content",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 200, description = "Transcode status", body = LessonHlsStatus),
        (status = 403, description = "Not enrolled and missing course.content.manage or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such lesson, or it was never a video upload", body = ProblemDetails)
    )
)]
async fn lesson_hls(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<LessonHlsStatus>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let (_, section_id) = lesson_module_and_section(&mut conn, id).await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let manages = access.allows(keys::COURSE_CONTENT_MANAGE, &resource);
    if !manages && !can_view(&access, &mut conn, section_id).await? {
        return Err(forbidden());
    }
    type HlsStatusRow = (String, Option<String>, Option<String>, bool, bool);
    let row: Option<HlsStatusRow> = sqlx::query_as(
        "SELECT t.status, t.manifest_key, t.error, l.published, \
         ((l.available_from IS NULL OR l.available_from <= current_date) \
          AND (l.prerequisite_lesson_id IS NULL \
               OR EXISTS (SELECT 1 FROM lesson_completions lc \
                          WHERE lc.lesson_id = l.prerequisite_lesson_id \
                            AND lc.student_user_id = $2))) AS available \
         FROM lesson_video_transcodes t JOIN lessons l ON l.id = t.lesson_id \
         WHERE t.lesson_id = $1",
    )
    .bind(id)
    .bind(access.user_id())
    .fetch_optional(&mut *conn)
    .await?;
    let (status, manifest_key, error, published, available) = row.ok_or_else(|| {
        ApiError::NotFound("No such lesson, or it was never a video upload".into())
    })?;
    if (!published || !available) && !manages {
        return Err(ApiError::NotFound(
            "No such lesson, or it was never a video upload".into(),
        ));
    }
    let manifest_url = match (&manifest_key, status.as_str()) {
        (Some(_), "ready") => {
            let playback_token = new_id();
            sqlx::query(
                "INSERT INTO lesson_video_playback_sessions \
                 (token, lesson_id, user_id, may_view_unpublished, expires_at) \
                 VALUES ($1, $2, $3, $4, now() + ($5 * interval '1 second'))",
            )
            .bind(playback_token)
            .bind(id)
            .bind(access.user_id())
            .bind(manages)
            .bind(DOWNLOAD_URL_TTL.as_secs() as i64)
            .execute(&mut *conn)
            .await?;
            Some(format!(
                "https://{}.{}/v1/lesson-playback/{playback_token}/manifest",
                access.user.tenant.record.context.slug, state.platform_domain
            ))
        }
        _ => None,
    };
    Ok(Json(LessonHlsStatus {
        status,
        manifest_url,
        error,
    }))
}

#[utoipa::path(
    get,
    path = "/v1/lesson-playback/{token}/manifest",
    tag = "content",
    params(("token" = Uuid, Path, description = "Unpublished playback capability")),
    responses((status = 200, description = "HLS manifest", content_type = "application/vnd.apple.mpegurl"))
)]
async fn playback_manifest(
    State(state): State<AppState>,
    Path(token): Path<Uuid>,
    tenant: Tenant,
) -> Result<Response, ApiError> {
    let manifest_key = refresh_playback_session(&tenant, token).await?;
    let bucket = crate::storage::bucket_name_for_tenant(&state, &tenant);
    let object = state
        .storage
        .get_object()
        .bucket(&bucket)
        .key(&manifest_key)
        .send()
        .await
        .map_err(|error| ApiError::Internal(error.into()))?;
    let manifest = object
        .body
        .collect()
        .await
        .map_err(|error| ApiError::Internal(error.into()))?
        .into_bytes();
    let manifest = std::str::from_utf8(&manifest)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("HLS manifest is not UTF-8")))?;
    let token_url = format!(
        "https://{}.{}/v1/lesson-playback/{token}/segments/",
        tenant.record.context.slug, state.platform_domain
    );
    let mut rewritten = String::with_capacity(manifest.len() + 256);
    for line in manifest.lines() {
        if line.is_empty() || line.starts_with('#') {
            rewritten.push_str(line);
        } else {
            if !valid_segment_name(line) {
                return Err(ApiError::Internal(anyhow::anyhow!(
                    "invalid HLS segment name"
                )));
            }
            rewritten.push_str(&token_url);
            rewritten.push_str(line);
        }
        rewritten.push('\n');
    }
    Response::builder()
        .header("content-type", "application/vnd.apple.mpegurl")
        .body(axum::body::Body::from(rewritten))
        .map_err(|error| ApiError::Internal(error.into()))
}

#[utoipa::path(
    get,
    path = "/v1/lesson-playback/{token}/segments/{name}",
    tag = "content",
    params(
        ("token" = Uuid, Path, description = "Unpublished playback capability"),
        ("name" = String, Path, description = "HLS segment filename")
    ),
    responses((status = 307, description = "Short-lived segment URL"))
)]
async fn playback_segment(
    State(state): State<AppState>,
    Path((token, name)): Path<(Uuid, String)>,
    tenant: Tenant,
) -> Result<impl IntoResponse, ApiError> {
    if !valid_segment_name(&name) {
        return Err(ApiError::NotFound("No playable video found".into()));
    }
    let manifest_key = refresh_playback_session(&tenant, token).await?;
    let prefix = manifest_key
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("invalid HLS manifest key")))?;
    let bucket = crate::storage::bucket_name_for_tenant(&state, &tenant);
    let url = mlms_storage::presign_download(
        &state.storage,
        &bucket,
        &format!("{prefix}/{name}"),
        DOWNLOAD_URL_TTL,
    )
    .await
    .map_err(ApiError::Internal)?;
    Ok(Redirect::temporary(&url))
}

fn valid_segment_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

async fn refresh_playback_session(tenant: &Tenant, token: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar(
        "UPDATE lesson_video_playback_sessions s SET expires_at = now() + ($2 * interval '1 second') \
         FROM lesson_video_transcodes t JOIN lessons l ON l.id = t.lesson_id \
         WHERE s.token = $1 AND s.lesson_id = l.id AND s.expires_at > now() \
           AND t.status = 'ready' \
           AND ((l.published AND (l.available_from IS NULL OR l.available_from <= current_date) \
                 AND (l.prerequisite_lesson_id IS NULL \
                      OR EXISTS (SELECT 1 FROM lesson_completions lc \
                                 WHERE lc.lesson_id = l.prerequisite_lesson_id \
                                   AND lc.student_user_id = s.user_id))) \
                OR s.may_view_unpublished) \
         RETURNING t.manifest_key",
    )
    .bind(token)
    .bind(DOWNLOAD_URL_TTL.as_secs() as i64)
    .fetch_optional(&tenant.db)
    .await?
    .flatten()
    .ok_or_else(|| ApiError::NotFound("No playable video found".into()))
}

/// Marks a lesson complete for the caller. Idempotent: completing an
/// already-completed lesson again just leaves it completed, the same way
/// `mark_read`-style endpoints elsewhere in this app treat repeating an
/// action that already holds.
#[utoipa::path(
    post,
    path = "/v1/lessons/{id}/complete",
    tag = "content",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Lesson id")),
    responses(
        (status = 204, description = "Marked complete"),
        (status = 403, description = "Not enrolled and missing course.content.manage or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such lesson"),
        (status = 422, description = "Not yet available (unpublished, not released yet, or its prerequisite isn't complete)", body = ProblemDetails)
    )
)]
async fn complete_lesson(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let (_, section_id) = lesson_module_and_section(&mut tx, id).await?;
    if !can_view(&access, &mut tx, section_id).await? {
        return Err(forbidden());
    }
    let row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT published, \
         ((available_from IS NULL OR available_from <= current_date) \
          AND (prerequisite_lesson_id IS NULL \
               OR EXISTS (SELECT 1 FROM lesson_completions lc \
                          WHERE lc.lesson_id = lessons.prerequisite_lesson_id \
                            AND lc.student_user_id = $2))) AS available \
         FROM lessons WHERE id = $1",
    )
    .bind(id)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    let (published, available) = row.ok_or_else(|| ApiError::NotFound("No such lesson".into()))?;
    if !published || !available {
        return Err(ApiError::Unprocessable(
            "This lesson isn't available yet".into(),
        ));
    }
    sqlx::query(
        "INSERT INTO lesson_completions (lesson_id, student_user_id) VALUES ($1, $2) \
         ON CONFLICT (lesson_id, student_user_id) DO NOTHING",
    )
    .bind(id)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use mlms_config::Settings;

    use super::*;

    /// `playback_manifest` and `playback_segment` are two distinct GET
    /// endpoints on different paths; grouping them in one `routes!(...)`
    /// call (meant for method variants of a *single* path, like
    /// `routes!(update_module, delete_module)` above) made utoipa_axum
    /// register both under the first handler's path, so the router panicked
    /// at startup with "two method routes that both handle GET" -- only
    /// ever caught once an e2e test got far enough to actually build the
    /// app (see TestEnv::start_with). This builds the whole router the same
    /// way, without needing a reachable database, to catch it earlier.
    #[tokio::test]
    async fn routes_register_without_a_path_conflict() {
        let settings = Settings::defaults(0);
        let state = crate::AppState::from_settings(&settings).expect("lms state");
        let _router = crate::app(state, &settings.http);
    }

    #[test]
    fn hls_segment_names_cannot_escape_the_playlist_directory() {
        assert!(valid_segment_name("segment-001.ts"));
        assert!(valid_segment_name("index_0.ts"));
        assert!(!valid_segment_name("../private.ts"));
        assert!(!valid_segment_name("nested/segment.ts"));
        assert!(!valid_segment_name(".."));
    }

    #[test]
    fn titles_are_checked() {
        assert!(normalise_title("Week 1").is_ok());
        assert!(normalise_title("").is_err());
        assert!(normalise_title(&"x".repeat(201)).is_err());
    }

    #[test]
    fn lesson_kinds_are_validated() {
        let text = LessonBody {
            title: "Intro".into(),
            kind: "text".into(),
            body: Some("Welcome".into()),
            file_name: None,
            file_size: None,
            content_type: None,
            position: None,
            published: true,
            available_from: None,
            prerequisite_lesson_id: None,
        };
        assert!(validate_lesson(&text).is_ok());

        let bad_link = LessonBody {
            kind: "link".into(),
            body: Some("not-a-url".into()),
            ..blank()
        };
        assert!(validate_lesson(&bad_link).is_err());

        let good_link = LessonBody {
            kind: "link".into(),
            body: Some("https://example.com/slides".into()),
            ..blank()
        };
        assert!(validate_lesson(&good_link).is_ok());

        let file_missing_name = LessonBody {
            kind: "file".into(),
            content_type: Some("application/pdf".into()),
            file_size: Some(1024),
            ..blank()
        };
        assert!(validate_lesson(&file_missing_name).is_err());

        let too_big = LessonBody {
            kind: "file".into(),
            file_name: Some("lecture.mp4".into()),
            content_type: Some("video/mp4".into()),
            file_size: Some(MAX_FILE_BYTES + 1),
            ..blank()
        };
        assert!(validate_lesson(&too_big).is_err());

        let unknown_kind = LessonBody {
            kind: "quiz".into(),
            ..blank()
        };
        assert!(validate_lesson(&unknown_kind).is_err());
    }

    fn blank() -> LessonBody {
        LessonBody {
            title: "Lesson".into(),
            kind: "text".into(),
            body: None,
            file_name: None,
            file_size: None,
            content_type: None,
            position: None,
            published: true,
            available_from: None,
            prerequisite_lesson_id: None,
        }
    }

    #[test]
    fn available_from_is_checked() {
        assert_eq!(normalise_available_from(None).expect("valid"), None);
        assert_eq!(
            normalise_available_from(Some("2026-09-01")).expect("valid"),
            Some("2026-09-01".to_owned())
        );
        assert!(normalise_available_from(Some("not-a-date")).is_err());
    }

    #[test]
    fn storage_keys_avoid_path_separators() {
        let section = Uuid::now_v7();
        let lesson = Uuid::now_v7();
        let key = storage_key(section, lesson, "../../etc/passwd");
        let prefix = format!("sections/{section}/content/{lesson}/");
        let name = key.strip_prefix(&prefix).expect("prefix");
        assert!(!name.contains('/'));
        assert!(!name.contains('\\'));
    }
}
