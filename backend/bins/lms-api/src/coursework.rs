//! Assignments and their submissions (PLAN.md §6: instructions,
//! due dates, late policy, file/text submissions, point grading and
//! feedback, plus anchored comments). Named to avoid clashing with
//! `assignments.rs`, which is role *assignments*, not homework.
//!
//! Plain point grading lives here (`grade_submission`); rubric-structured
//! grading is `rubrics.rs`'s own module, which this file only defers to
//! once an assignment has a rubric. Attaches to the section, like
//! enrolment, the timetable, course content and attendance.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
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
use crate::courses::section_resource;
use crate::csv_import;
use crate::results_workflow;
use crate::storage::{bucket_name, safe_file_name};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_assignments, create_assignment))
        .routes(routes!(update_assignment, delete_assignment))
        .routes(routes!(list_submissions))
        .routes(routes!(get_my_submission, put_my_submission))
        .routes(routes!(grade_submission))
        .routes(routes!(import_grades))
        .routes(routes!(download_submission))
        .routes(routes!(my_assignments))
        .routes(routes!(gradebook))
        .routes(routes!(list_annotations, create_annotation))
        .routes(routes!(delete_annotation))
}

/// Upload URLs are valid for this long.
const UPLOAD_URL_TTL: Duration = Duration::from_secs(15 * 60);
/// Download URLs are valid for this long.
const DOWNLOAD_URL_TTL: Duration = Duration::from_secs(5 * 60);
/// Files larger than this are refused.
const MAX_FILE_BYTES: i64 = 500 * 1024 * 1024;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Assignment {
    pub id: Uuid,
    pub section_id: Uuid,
    pub title: String,
    pub instructions: Option<String>,
    /// RFC 3339, or `null` for no due date.
    pub due_at: Option<String>,
    pub max_points: f64,
    pub allow_late: bool,
    pub published: bool,
    /// The assessment category this counts toward in the weighted
    /// gradebook, or `null` for uncategorised.
    pub category_id: Option<Uuid>,
}

/// `SELECT` for [`Assignment`] followed by the given clause.
macro_rules! assignment_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, section_id, title, instructions, \
             to_json(due_at) #>> '{}' AS due_at, max_points::float8 AS max_points, \
             allow_late, published, category_id FROM assignments ",
            $rest
        )
    };
}

pub(crate) async fn fetch_assignment(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Assignment, ApiError> {
    sqlx::query_as(assignment_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such assignment".into()))
}

/// Requires `assessment.manage` for the section; returns its resource.
pub(crate) async fn require_manage(
    access: &Access,
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<Resource, ApiError> {
    let resource = section_resource(conn, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;
    Ok(resource)
}

/// Managers and graders see everything; anyone else needs an active
/// enrolment (and then only published assignments).
pub(crate) async fn can_view(
    access: &Access,
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<bool, ApiError> {
    let resource = section_resource(conn, section_id).await?;
    if access.allows(keys::ASSESSMENT_MANAGE, &resource)
        || access.allows(keys::GRADE_EDIT, &resource)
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

pub(crate) fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

pub(crate) fn normalise_title(title: &str) -> Result<String, ApiError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    Ok(title.to_owned())
}

fn normalise_instructions(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// A section's assignments, by due date then title. Unpublished ones are
/// hidden from anyone who can't manage them.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/assignments",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Assignments", body = [Assignment]),
        (status = 403, description = "Not enrolled and missing assessment.manage or grade.edit", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_assignments(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<Assignment>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let manages = access.allows(keys::ASSESSMENT_MANAGE, &resource)
        || access.allows(keys::GRADE_EDIT, &resource);
    if !manages && !can_view(&access, &mut conn, section_id).await? {
        return Err(forbidden());
    }
    let assignments = sqlx::query_as(assignment_select!(
        "WHERE section_id = $1 AND ($2 OR published) ORDER BY due_at NULLS LAST, title"
    ))
    .bind(section_id)
    .bind(manages)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(assignments))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AssignmentBody {
    pub title: String,
    pub instructions: Option<String>,
    /// RFC 3339; omit for no due date.
    pub due_at: Option<String>,
    #[serde(default = "default_max_points")]
    pub max_points: f64,
    #[serde(default = "default_true")]
    pub allow_late: bool,
    #[serde(default = "default_true")]
    pub published: bool,
    /// Must be one of the section's own categories, or omitted/`null` to
    /// leave it uncategorised.
    #[serde(default)]
    pub category_id: Option<Uuid>,
}

fn default_max_points() -> f64 {
    100.0
}

fn default_true() -> bool {
    true
}

fn validate_points(points: f64) -> Result<(), ApiError> {
    if points > 0.0 && points.is_finite() {
        Ok(())
    } else {
        Err(ApiError::Unprocessable(
            "max_points must be a positive number".into(),
        ))
    }
}

/// A category id must belong to the same section it's used from.
pub(crate) async fn validate_category(
    conn: &mut PgConnection,
    section_id: Uuid,
    category_id: Option<Uuid>,
) -> Result<(), ApiError> {
    let Some(category_id) = category_id else {
        return Ok(());
    };
    let belongs: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM assessment_categories WHERE id = $1 AND section_id = $2)",
    )
    .bind(category_id)
    .bind(section_id)
    .fetch_one(&mut *conn)
    .await?;
    if belongs {
        Ok(())
    } else {
        Err(ApiError::Unprocessable(
            "category_id must be one of this section's categories".into(),
        ))
    }
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/assignments",
    tag = "assessments",
    security(("bearer" = [])),
    request_body = AssignmentBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Created", body = Assignment),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid title, due date or max_points", body = ProblemDetails)
    )
)]
async fn create_assignment(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<AssignmentBody>,
) -> Result<(StatusCode, Json<Assignment>), ApiError> {
    let title = normalise_title(&body.title)?;
    validate_points(body.max_points)?;
    let mut tx = access.db().begin().await?;
    require_manage(&access, &mut tx, section_id).await?;
    validate_category(&mut tx, section_id, body.category_id).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO assignments \
         (id, section_id, title, instructions, due_at, max_points, allow_late, published, category_id) \
         VALUES ($1, $2, $3, $4, $5::timestamptz, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(section_id)
    .bind(&title)
    .bind(normalise_instructions(body.instructions.as_deref()))
    .bind(&body.due_at)
    .bind(body.max_points)
    .bind(body.allow_late)
    .bind(body.published)
    .bind(body.category_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(_) => ApiError::Unprocessable("Invalid due date".into()),
        _ => err.into(),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "assignment.created",
        "assignment",
        &id.to_string(),
        json!({ "section_id": section_id, "title": title }),
    )
    .await?;
    let assignment = fetch_assignment(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(assignment)))
}

#[utoipa::path(
    patch,
    path = "/v1/assignments/{id}",
    tag = "assessments",
    security(("bearer" = [])),
    request_body = AssignmentBody,
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 200, description = "Updated", body = Assignment),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such assignment", body = ProblemDetails),
        (status = 422, description = "Invalid title, due date or max_points", body = ProblemDetails)
    )
)]
async fn update_assignment(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<AssignmentBody>,
) -> Result<Json<Assignment>, ApiError> {
    let title = normalise_title(&body.title)?;
    validate_points(body.max_points)?;
    let mut tx = access.db().begin().await?;
    let current = fetch_assignment(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    validate_category(&mut tx, current.section_id, body.category_id).await?;
    sqlx::query(
        "UPDATE assignments SET title = $2, instructions = $3, due_at = $4::timestamptz, \
         max_points = $5, allow_late = $6, published = $7, category_id = $8, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(normalise_instructions(body.instructions.as_deref()))
    .bind(&body.due_at)
    .bind(body.max_points)
    .bind(body.allow_late)
    .bind(body.published)
    .bind(body.category_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(_) => ApiError::Unprocessable("Invalid due date".into()),
        _ => err.into(),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "assignment.updated",
        "assignment",
        &id.to_string(),
        json!({ "title": title, "published": body.published }),
    )
    .await?;
    let assignment = fetch_assignment(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(assignment))
}

#[utoipa::path(
    delete,
    path = "/v1/assignments/{id}",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 204, description = "Deleted, with its submissions and their files"),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such assignment", body = ProblemDetails)
    )
)]
async fn delete_assignment(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = fetch_assignment(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    let files: Vec<String> = sqlx::query_scalar(
        "SELECT storage_key FROM assignment_submissions \
         WHERE assignment_id = $1 AND storage_key IS NOT NULL",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM assignments WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "assignment.deleted",
        "assignment",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    let bucket = bucket_name(&state, &access);
    for key in files {
        if let Err(err) = mlms_storage::delete_object(&state.storage, &bucket, &key).await {
            tracing::warn!(error = %err, key, "leaving an orphaned object after deleting its assignment");
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Submission {
    pub id: Uuid,
    pub assignment_id: Uuid,
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    pub text_response: Option<String>,
    pub file_name: Option<String>,
    pub file_size: Option<i64>,
    pub content_type: Option<String>,
    pub submitted_at: String,
    pub late: bool,
    pub score: Option<f64>,
    pub feedback: Option<String>,
    pub graded_at: Option<String>,
}

/// `SELECT` for [`Submission`] followed by the given clause.
macro_rules! submission_select {
    ($rest:literal) => {
        concat!(
            "SELECT s.id, s.assignment_id, s.student_user_id, st.student_id, u.display_name, \
             s.text_response, s.file_name, s.file_size::int8 AS file_size, s.content_type, \
             to_json(s.submitted_at) #>> '{}' AS submitted_at, s.late, \
             s.score::float8 AS score, s.feedback, to_json(s.graded_at) #>> '{}' AS graded_at \
             FROM assignment_submissions s \
             JOIN students st ON st.user_id = s.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

pub(crate) async fn fetch_submission(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Submission, ApiError> {
    sqlx::query_as(submission_select!("WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such submission".into()))
}

/// An assignment's submissions, by student ID.
#[utoipa::path(
    get,
    path = "/v1/assignments/{id}/submissions",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 200, description = "Submissions", body = [Submission]),
        (status = 403, description = "Missing assessment.manage or grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such assignment", body = ProblemDetails)
    )
)]
async fn list_submissions(
    access: Access,
    Path(assignment_id): Path<Uuid>,
) -> Result<Json<Vec<Submission>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let assignment = fetch_assignment(&mut conn, assignment_id).await?;
    let resource = section_resource(&mut conn, assignment.section_id).await?;
    if !access.allows(keys::ASSESSMENT_MANAGE, &resource)
        && !access.allows(keys::GRADE_EDIT, &resource)
    {
        return Err(forbidden());
    }
    let submissions = sqlx::query_as(submission_select!(
        "WHERE s.assignment_id = $1 ORDER BY st.student_id"
    ))
    .bind(assignment_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(submissions))
}

/// The signed-in student's own submission for the assignment, if any.
#[utoipa::path(
    get,
    path = "/v1/assignments/{id}/submissions/me",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 200, description = "The submission, or null", body = Option<Submission>),
        (status = 404, description = "No such assignment", body = ProblemDetails)
    )
)]
async fn get_my_submission(
    access: Access,
    Path(assignment_id): Path<Uuid>,
) -> Result<Json<Option<Submission>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    fetch_assignment(&mut conn, assignment_id).await?;
    let submission = sqlx::query_as(submission_select!(
        "WHERE s.assignment_id = $1 AND s.student_user_id = $2"
    ))
    .bind(assignment_id)
    .bind(access.user_id())
    .fetch_optional(&mut *conn)
    .await?;
    Ok(Json(submission))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SubmitBody {
    pub text_response: Option<String>,
    /// Required to submit a file; omit for a text-only submission.
    pub file_name: Option<String>,
    pub content_type: Option<String>,
    pub file_size: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SubmissionCreated {
    #[serde(flatten)]
    pub submission: Submission,
    /// Present when a file was declared: `PUT` the bytes here directly.
    pub upload_url: Option<String>,
}

/// Submits or resubmits the signed-in student's work. A resubmission
/// overwrites the previous one and clears any grade already on it.
#[utoipa::path(
    put,
    path = "/v1/assignments/{id}/submissions/me",
    tag = "assessments",
    security(("bearer" = [])),
    request_body = SubmitBody,
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 200, description = "Submitted", body = SubmissionCreated),
        (status = 403, description = "Not actively enrolled in the section", body = ProblemDetails),
        (status = 404, description = "No such assignment", body = ProblemDetails),
        (status = 409, description = "Past due and late submissions aren't accepted", body = ProblemDetails),
        (status = 422, description = "Neither text nor a file given, or invalid file metadata", body = ProblemDetails)
    )
)]
async fn put_my_submission(
    State(state): State<AppState>,
    access: Access,
    Path(assignment_id): Path<Uuid>,
    Json(body): Json<SubmitBody>,
) -> Result<Json<SubmissionCreated>, ApiError> {
    let text_response = body
        .text_response
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    let file = match (&body.file_name, &body.content_type, body.file_size) {
        (None, None, None) => None,
        (Some(file_name), Some(content_type), Some(file_size)) => {
            let file_name = file_name.trim();
            if file_name.is_empty() || file_name.chars().count() > 255 {
                return Err(ApiError::Unprocessable("Invalid file_name".into()));
            }
            if content_type.trim().is_empty() {
                return Err(ApiError::Unprocessable("Invalid content_type".into()));
            }
            if !(0..=MAX_FILE_BYTES).contains(&file_size) {
                return Err(ApiError::Unprocessable(format!(
                    "file_size must be 0–{MAX_FILE_BYTES} bytes"
                )));
            }
            Some((
                file_name.to_owned(),
                content_type.trim().to_owned(),
                file_size,
            ))
        }
        _ => {
            return Err(ApiError::Unprocessable(
                "file_name, content_type and file_size must all be given together".into(),
            ));
        }
    };
    if text_response.is_none() && file.is_none() {
        return Err(ApiError::Unprocessable(
            "Submit text, a file, or both".into(),
        ));
    }

    let mut tx = access.db().begin().await?;
    let assignment = fetch_assignment(&mut tx, assignment_id).await?;
    let enrolled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM enrollments \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
    )
    .bind(assignment.section_id)
    .bind(access.user_id())
    .fetch_one(&mut *tx)
    .await?;
    if !enrolled {
        return Err(forbidden());
    }

    let late = match &assignment.due_at {
        Some(due_at) => {
            let is_late: bool = sqlx::query_scalar("SELECT now() > $1::timestamptz")
                .bind(due_at)
                .fetch_one(&mut *tx)
                .await?;
            if is_late && !assignment.allow_late {
                return Err(ApiError::Conflict(
                    "This assignment doesn't accept late submissions".into(),
                ));
            }
            is_late
        }
        None => false,
    };

    let id = new_id();
    let (upload_url, file_name, file_size, content_type, storage_key) = match &file {
        None => (None, None, None, None, None),
        Some((file_name, content_type, file_size)) => {
            let key = format!(
                "sections/{}/submissions/{assignment_id}/{}/{}",
                assignment.section_id,
                access.user_id(),
                safe_file_name(file_name)
            );
            let bucket = bucket_name(&state, &access);
            let url = mlms_storage::presign_upload(
                &state.storage,
                &bucket,
                &key,
                content_type,
                UPLOAD_URL_TTL,
            )
            .await
            .map_err(ApiError::Internal)?;
            (
                Some(url),
                Some(file_name.clone()),
                Some(*file_size),
                Some(content_type.clone()),
                Some(key),
            )
        }
    };

    sqlx::query(
        "INSERT INTO assignment_submissions \
         (id, assignment_id, student_user_id, text_response, storage_key, file_name, file_size, content_type, late) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (assignment_id, student_user_id) DO UPDATE SET \
         text_response = $4, storage_key = $5, file_name = $6, file_size = $7, content_type = $8, \
         submitted_at = now(), late = $9, score = NULL, feedback = NULL, graded_by = NULL, graded_at = NULL",
    )
    .bind(id)
    .bind(assignment_id)
    .bind(access.user_id())
    .bind(&text_response)
    .bind(&storage_key)
    .bind(&file_name)
    .bind(file_size)
    .bind(&content_type)
    .bind(late)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "submission.created",
        "assignment",
        &assignment_id.to_string(),
        json!({ "late": late }),
    )
    .await?;
    let submission: Submission = sqlx::query_as(submission_select!(
        "WHERE s.assignment_id = $1 AND s.student_user_id = $2"
    ))
    .bind(assignment_id)
    .bind(access.user_id())
    .fetch_one(&mut *tx)
    .await?;
    // A resubmission just cleared the grade above; any rubric scores or
    // anchored comments were for the old content, so they go with it.
    sqlx::query("DELETE FROM submission_criterion_scores WHERE submission_id = $1")
        .bind(submission.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM submission_annotations WHERE submission_id = $1")
        .bind(submission.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(SubmissionCreated {
        submission,
        upload_url,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GradeBody {
    pub score: f64,
    pub feedback: Option<String>,
}

#[utoipa::path(
    patch,
    path = "/v1/submissions/{id}/grade",
    tag = "assessments",
    security(("bearer" = [])),
    request_body = GradeBody,
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 200, description = "Graded", body = Submission),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such submission", body = ProblemDetails),
        (status = 409, description = "This assignment has a rubric; use PUT /v1/submissions/{id}/rubric-scores instead", body = ProblemDetails),
        (status = 422, description = "score is negative or exceeds the assignment's max_points", body = ProblemDetails)
    )
)]
async fn grade_submission(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<GradeBody>,
) -> Result<Json<Submission>, ApiError> {
    let mut tx = access.db().begin().await?;
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.assignment_id, a.section_id FROM assignment_submissions s \
         JOIN assignments a ON a.id = s.assignment_id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (assignment_id, section_id) =
        row.ok_or_else(|| ApiError::NotFound("No such submission".into()))?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;
    let has_rubric: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM assignment_rubrics WHERE assignment_id = $1)",
    )
    .bind(assignment_id)
    .fetch_one(&mut *tx)
    .await?;
    if has_rubric {
        return Err(ApiError::Conflict(
            "This assignment uses a rubric; grade it with PUT /v1/submissions/{id}/rubric-scores"
                .into(),
        ));
    }
    let assignment = fetch_assignment(&mut tx, assignment_id).await?;
    if !(0.0..=assignment.max_points).contains(&body.score) || !body.score.is_finite() {
        return Err(ApiError::Unprocessable(format!(
            "score must be 0–{}",
            assignment.max_points
        )));
    }
    let feedback = body
        .feedback
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty());
    sqlx::query(
        "UPDATE assignment_submissions SET score = $2, feedback = $3, graded_by = $4, graded_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(body.score)
    .bind(feedback)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "submission.graded",
        "assignment_submission",
        &id.to_string(),
        json!({ "score": body.score }),
    )
    .await?;
    let submission = sqlx::query_as(submission_select!("WHERE s.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(submission))
}

#[derive(Debug, Deserialize, IntoParams)]
struct GradeImportQuery {
    /// Validate every row and roll back without saving.
    #[serde(default)]
    dry_run: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GradeImportRow {
    pub line: usize,
    pub student_id: String,
    pub display_name: Option<String>,
    pub score: Option<f64>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GradeImportReport {
    pub dry_run: bool,
    pub applied: bool,
    pub valid_count: usize,
    pub error_count: usize,
    pub rows: Vec<GradeImportRow>,
}

const GRADE_IMPORT_COLUMNS: &[&str] = &["student_id", "score", "feedback"];

/// Imports scores for an assignment from CSV (`student_id,score[,feedback]`).
/// Preview with `?dry_run=true`; commits atomically only when every row is
/// valid and results for the section have not been published.
#[utoipa::path(
    post,
    path = "/v1/assignments/{id}/grades/import",
    tag = "coursework",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Assignment id"),
        GradeImportQuery
    ),
    request_body(content = String, content_type = "text/csv"),
    responses(
        (status = 200, description = "Import preview or applied report", body = GradeImportReport),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such assignment", body = ProblemDetails),
        (status = 409, description = "Assignment uses a rubric or section results are already published", body = ProblemDetails),
        (status = 422, description = "Invalid CSV structure", body = ProblemDetails)
    )
)]
async fn import_grades(
    access: Access,
    Path(assignment_id): Path<Uuid>,
    Query(query): Query<GradeImportQuery>,
    body: String,
) -> Result<Json<GradeImportReport>, ApiError> {
    let records = csv_import::parse(&body, GRADE_IMPORT_COLUMNS, "student_id")?;

    let mut tx = access.db().begin().await?;
    let assignment = fetch_assignment(&mut tx, assignment_id).await?;
    let resource = section_resource(&mut tx, assignment.section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;
    results_workflow::ensure_results_not_published(&mut tx, assignment.section_id).await?;

    let has_rubric: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM assignment_rubrics WHERE assignment_id = $1)",
    )
    .bind(assignment_id)
    .fetch_one(&mut *tx)
    .await?;
    if has_rubric {
        return Err(ApiError::Conflict(
            "This assignment uses a rubric; CSV score import only applies to point-graded assignments"
                .into(),
        ));
    }

    let mut rows = Vec::with_capacity(records.len());
    let mut valid_count = 0usize;
    let mut error_count = 0usize;
    let mut seen_students = std::collections::HashSet::new();

    for record in &records {
        let student_id_code = record.text("student_id").trim().to_owned();
        if student_id_code.is_empty() {
            error_count += 1;
            rows.push(GradeImportRow {
                line: record.line,
                student_id: student_id_code,
                display_name: None,
                score: None,
                error: Some("Missing student_id".into()),
            });
            continue;
        }
        if !seen_students.insert(student_id_code.to_ascii_lowercase()) {
            error_count += 1;
            rows.push(GradeImportRow {
                line: record.line,
                student_id: student_id_code,
                display_name: None,
                score: None,
                error: Some("Duplicate student_id in CSV".into()),
            });
            continue;
        }

        let student: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT st.user_id, u.display_name \
             FROM students st \
             JOIN users u ON u.id = st.user_id \
             JOIN enrollments e ON e.student_user_id = st.user_id \
             WHERE st.student_id = $1 AND e.section_id = $2 AND e.status = 'active'",
        )
        .bind(&student_id_code)
        .bind(assignment.section_id)
        .fetch_optional(&mut *tx)
        .await?;

        let Some((student_user_id, display_name)) = student else {
            error_count += 1;
            rows.push(GradeImportRow {
                line: record.line,
                student_id: student_id_code,
                display_name: None,
                score: None,
                error: Some("Student is not actively enrolled in this section".into()),
            });
            continue;
        };

        let raw_score = record.text("score").trim();
        let parsed_score = raw_score.parse::<f64>().ok();
        let Some(score) = parsed_score.filter(|s| s.is_finite() && (0.0..=assignment.max_points).contains(s)) else {
            error_count += 1;
            rows.push(GradeImportRow {
                line: record.line,
                student_id: student_id_code,
                display_name: Some(display_name),
                score: parsed_score,
                error: Some(format!("Score must be a number between 0 and {}", assignment.max_points)),
            });
            continue;
        };

        let feedback = record.get("feedback").map(str::trim).filter(|f| !f.is_empty());

        sqlx::query(
            "INSERT INTO assignment_submissions \
                (id, assignment_id, student_user_id, text_response, score, feedback, graded_by, graded_at) \
             VALUES ($1, $2, $3, 'Offline submission (imported via CSV)', $4, $5, $6, now()) \
             ON CONFLICT (assignment_id, student_user_id) DO UPDATE \
             SET score = EXCLUDED.score, \
                 feedback = COALESCE(EXCLUDED.feedback, assignment_submissions.feedback), \
                 graded_by = EXCLUDED.graded_by, \
                 graded_at = now()",
        )
        .bind(new_id())
        .bind(assignment_id)
        .bind(student_user_id)
        .bind(score)
        .bind(feedback)
        .bind(access.user_id())
        .execute(&mut *tx)
        .await?;

        valid_count += 1;
        rows.push(GradeImportRow {
            line: record.line,
            student_id: student_id_code,
            display_name: Some(display_name),
            score: Some(score),
            error: None,
        });
    }

    if query.dry_run || error_count > 0 {
        tx.rollback().await?;
        return Ok(Json(GradeImportReport {
            dry_run: query.dry_run,
            applied: false,
            valid_count,
            error_count,
            rows,
        }));
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "grades.imported",
        "assignment",
        &assignment_id.to_string(),
        json!({ "count": valid_count }),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(GradeImportReport {
        dry_run: false,
        applied: true,
        valid_count,
        error_count: 0,
        rows,
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DownloadUrl {
    pub url: String,
    pub expires_in: u64,
}

/// A short-lived URL to download a submission's file. The owning student,
/// or anyone with `assessment.manage`/`grade.edit` for the section.
#[utoipa::path(
    get,
    path = "/v1/submissions/{id}/download",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 200, description = "Download URL", body = DownloadUrl),
        (status = 403, description = "Not the submitting student, and missing assessment.manage or grade.edit", body = ProblemDetails),
        (status = 404, description = "No such submission, or it has no file", body = ProblemDetails)
    )
)]
async fn download_submission(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<DownloadUrl>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT s.student_user_id, a.section_id, s.storage_key FROM assignment_submissions s \
         JOIN assignments a ON a.id = s.assignment_id \
         WHERE s.id = $1 AND s.storage_key IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let (student_user_id, section_id, key) =
        row.ok_or_else(|| ApiError::NotFound("No such submission, or it has no file".into()))?;
    if student_user_id != access.user_id() {
        let resource = section_resource(&mut conn, section_id).await?;
        if !access.allows(keys::ASSESSMENT_MANAGE, &resource)
            && !access.allows(keys::GRADE_EDIT, &resource)
        {
            return Err(forbidden());
        }
    }
    let bucket = bucket_name(&state, &access);
    let url = mlms_storage::presign_download(&state.storage, &bucket, &key, DOWNLOAD_URL_TTL)
        .await
        .map_err(ApiError::Internal)?;
    Ok(Json(DownloadUrl {
        url,
        expires_in: DOWNLOAD_URL_TTL.as_secs(),
    }))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MyAssignment {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub assignment: Assignment,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    pub score: Option<f64>,
    pub submitted: bool,
}

/// The signed-in student's assignments across their active enrolments, by
/// due date (empty for other accounts).
#[utoipa::path(
    get,
    path = "/v1/me/assignments",
    tag = "assessments",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Assignments", body = [MyAssignment])
    )
)]
async fn my_assignments(access: Access) -> Result<Json<Vec<MyAssignment>>, ApiError> {
    let assignments = sqlx::query_as(
        "SELECT a.id, a.section_id, a.title, a.instructions, \
         to_json(a.due_at) #>> '{}' AS due_at, a.max_points::float8 AS max_points, \
         a.allow_late, a.published, a.category_id, sec.code AS section_code, \
         c.code AS course_code, c.title AS course_title, sub.score::float8 AS score, \
         (sub.id IS NOT NULL) AS submitted \
         FROM assignments a \
         JOIN enrollments e ON e.section_id = a.section_id \
         JOIN sections sec ON sec.id = a.section_id \
         JOIN course_offerings o ON o.id = sec.offering_id \
         JOIN courses c ON c.id = o.course_id \
         LEFT JOIN assignment_submissions sub \
             ON sub.assignment_id = a.id AND sub.student_user_id = e.student_user_id \
         WHERE e.student_user_id = $1 AND e.status = 'active' AND a.published \
         ORDER BY a.due_at NULLS LAST, a.title",
    )
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(assignments))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct GradebookRow {
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    /// One entry per graded-or-not assignment, in the same order as the
    /// response's own assignment list.
    pub scores: Vec<Option<f64>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Gradebook {
    pub assignments: Vec<Assignment>,
    pub rows: Vec<GradebookRow>,
}

/// A simple marks matrix: every student actively enrolled, every published
/// assignment, and the score where graded. An unweighted average of graded
/// work — not PLAN.md §6's configurable grade scales and category
/// weights, which are a separate, larger addition.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/gradebook",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Gradebook", body = Gradebook),
        (status = 403, description = "Missing grade.edit or org.structure.view for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn gradebook(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Gradebook>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    if !access.allows(keys::GRADE_EDIT, &resource)
        && !access.allows(keys::ORG_STRUCTURE_VIEW, &resource)
    {
        return Err(forbidden());
    }
    let assignments: Vec<Assignment> = sqlx::query_as(assignment_select!(
        "WHERE section_id = $1 AND published ORDER BY due_at NULLS LAST, title"
    ))
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    let students: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT e.student_user_id, st.student_id, u.display_name \
         FROM enrollments e \
         JOIN students st ON st.user_id = e.student_user_id \
         JOIN users u ON u.id = st.user_id \
         WHERE e.section_id = $1 AND e.status = 'active' ORDER BY st.student_id",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    let scores: Vec<(Uuid, Uuid, Option<f64>)> = sqlx::query_as(
        "SELECT s.assignment_id, s.student_user_id, s.score::float8 AS score \
         FROM assignment_submissions s \
         JOIN assignments a ON a.id = s.assignment_id WHERE a.section_id = $1",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    let rows = students
        .into_iter()
        .map(|(student_user_id, student_id, display_name)| {
            let row_scores = assignments
                .iter()
                .map(|assignment| {
                    scores
                        .iter()
                        .find(|(a, s, _)| *a == assignment.id && *s == student_user_id)
                        .and_then(|(_, _, score)| *score)
                })
                .collect();
            GradebookRow {
                student_user_id,
                student_id,
                display_name,
                scores: row_scores,
            }
        })
        .collect();
    Ok(Json(Gradebook { assignments, rows }))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Annotation {
    pub id: Uuid,
    pub submission_id: Uuid,
    pub author_user_id: Uuid,
    pub author_name: String,
    /// A free-form location the client interprets: a line number, a page
    /// number, a text offset range. The server never parses it.
    pub anchor: String,
    pub body: String,
    pub created_at: String,
}

macro_rules! annotation_select {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.submission_id, a.author_user_id, u.display_name AS author_name, \
             a.anchor, a.body, to_json(a.created_at) #>> '{}' AS created_at \
             FROM submission_annotations a JOIN users u ON u.id = a.author_user_id ",
            $rest
        )
    };
}

/// The submitting student, or anyone with `assessment.manage`/`grade.edit`
/// for the section.
async fn can_view_submission(
    access: &Access,
    conn: &mut PgConnection,
    submission: &Submission,
    section_id: Uuid,
) -> Result<bool, ApiError> {
    if submission.student_user_id == access.user_id() {
        return Ok(true);
    }
    let resource = section_resource(conn, section_id).await?;
    Ok(access.allows(keys::ASSESSMENT_MANAGE, &resource)
        || access.allows(keys::GRADE_EDIT, &resource))
}

/// A submission's anchored feedback comments, oldest first.
#[utoipa::path(
    get,
    path = "/v1/submissions/{id}/annotations",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 200, description = "Annotations", body = [Annotation]),
        (status = 403, description = "Not the submitting student, and missing assessment.manage or grade.edit", body = ProblemDetails),
        (status = 404, description = "No such submission", body = ProblemDetails)
    )
)]
async fn list_annotations(
    access: Access,
    Path(submission_id): Path<Uuid>,
) -> Result<Json<Vec<Annotation>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let submission = fetch_submission(&mut conn, submission_id).await?;
    let assignment = fetch_assignment(&mut conn, submission.assignment_id).await?;
    if !can_view_submission(&access, &mut conn, &submission, assignment.section_id).await? {
        return Err(forbidden());
    }
    let annotations = sqlx::query_as(annotation_select!(
        "WHERE a.submission_id = $1 ORDER BY a.created_at"
    ))
    .bind(submission_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(annotations))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AnnotationBody {
    pub anchor: String,
    pub body: String,
}

/// Leaves an anchored comment on a submission — a grader's own margin note,
/// distinct from the single overall `feedback` a grading call sets.
#[utoipa::path(
    post,
    path = "/v1/submissions/{id}/annotations",
    tag = "assessments",
    security(("bearer" = [])),
    request_body = AnnotationBody,
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 201, description = "Created", body = Annotation),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such submission", body = ProblemDetails),
        (status = 422, description = "Invalid anchor or body", body = ProblemDetails)
    )
)]
async fn create_annotation(
    access: Access,
    Path(submission_id): Path<Uuid>,
    Json(body): Json<AnnotationBody>,
) -> Result<(StatusCode, Json<Annotation>), ApiError> {
    let anchor = body.anchor.trim();
    if anchor.is_empty() || anchor.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "anchor must be 1–100 characters".into(),
        ));
    }
    let text = body.body.trim();
    if text.is_empty() || text.chars().count() > 2000 {
        return Err(ApiError::Unprocessable(
            "body must be 1–2000 characters".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let submission = fetch_submission(&mut tx, submission_id).await?;
    let assignment = fetch_assignment(&mut tx, submission.assignment_id).await?;
    let resource = section_resource(&mut tx, assignment.section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO submission_annotations (id, submission_id, author_user_id, anchor, body) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(submission_id)
    .bind(access.user_id())
    .bind(anchor)
    .bind(text)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "submission.annotated",
        "assignment_submission",
        &submission_id.to_string(),
        json!({ "anchor": anchor }),
    )
    .await?;
    let annotation = sqlx::query_as(annotation_select!("WHERE a.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(annotation)))
}

/// Removes one annotation. Any grader for the section, not just its author
/// — the same "any co-teacher may act" shape `grade_submission` itself
/// already has.
#[utoipa::path(
    delete,
    path = "/v1/annotations/{id}",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Annotation id")),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such annotation", body = ProblemDetails)
    )
)]
async fn delete_annotation(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let row: Option<Uuid> = sqlx::query_scalar(
        "SELECT a.section_id FROM submission_annotations sa \
         JOIN assignment_submissions s ON s.id = sa.submission_id \
         JOIN assignments a ON a.id = s.assignment_id \
         WHERE sa.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let section_id = row.ok_or_else(|| ApiError::NotFound("No such annotation".into()))?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;
    sqlx::query("DELETE FROM submission_annotations WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "submission.annotation_deleted",
        "assignment_submission",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_points_are_checked() {
        assert!(normalise_title("Essay 1").is_ok());
        assert!(normalise_title("").is_err());
        assert!(validate_points(100.0).is_ok());
        assert!(validate_points(0.0).is_err());
        assert!(validate_points(-5.0).is_err());
        assert!(validate_points(f64::NAN).is_err());
        assert!(validate_points(f64::INFINITY).is_err());
    }
}
