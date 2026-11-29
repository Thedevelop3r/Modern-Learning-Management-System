//! Quizzes with auto-grading (PLAN.md §6: MCQ, multi-select,
//! true/false, short answer, numeric; a question bank; randomised question
//! order; time limits) plus two manually
//! graded kinds: `essay` (free text) and `file_upload` (one file,
//! `coursework.rs`'s own presigned-upload/download shape reused directly).
//! Exams (scheduling, seating, moderation, webcam proctoring) are
//! a separate addition.
//!
//! A question lives in a section's bank (reusable across quizzes); a quiz
//! picks a subset of the bank with per-quiz point values. The five original
//! kinds still auto-grade on submit; an essay or file-upload answer's
//! `correct`/`points_awarded` stay `NULL` on submit instead -- pending
//! review, not wrong -- until a manager scores it through the new grading
//! endpoint below. Attaches to the section like the rest of coursework.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use rand::seq::SliceRandom;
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
use crate::storage::{bucket_name, safe_file_name};

const UPLOAD_URL_TTL: Duration = Duration::from_secs(15 * 60);
const DOWNLOAD_URL_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_FILE_BYTES: i64 = 500 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_questions, create_question))
        .routes(routes!(update_question, delete_question))
        .routes(routes!(list_quizzes, create_quiz))
        .routes(routes!(update_quiz, delete_quiz))
        .routes(routes!(list_items, set_items))
        .routes(routes!(start_attempt))
        .routes(routes!(get_attempt, submit_attempt))
        .routes(routes!(list_attempts))
        .routes(routes!(my_quizzes))
        .routes(routes!(grade_answer))
        .routes(routes!(download_answer_file))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

async fn require_manage(
    access: &Access,
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<Resource, ApiError> {
    let resource = section_resource(conn, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;
    Ok(resource)
}

async fn is_enrolled(
    conn: &mut PgConnection,
    section_id: Uuid,
    student_user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM enrollments \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
    )
    .bind(section_id)
    .bind(student_user_id)
    .fetch_one(&mut *conn)
    .await?)
}

fn normalise_prompt(prompt: &str) -> Result<String, ApiError> {
    let prompt = prompt.trim();
    if prompt.is_empty() || prompt.chars().count() > 2000 {
        return Err(ApiError::Unprocessable(
            "Prompts must be 1–2000 characters".into(),
        ));
    }
    Ok(prompt.to_owned())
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

// ------------------------------------------------------------- questions

#[derive(Debug, Deserialize, Serialize, ToSchema, Clone)]
pub struct QuestionOption {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Question {
    pub id: Uuid,
    pub section_id: Uuid,
    /// `mcq`, `multi_select`, `true_false`, `short_answer`, `numeric`,
    /// `essay` or `file_upload`.
    pub kind: String,
    pub prompt: String,
    pub options: Option<serde_json::Value>,
    pub correct_options: Option<serde_json::Value>,
    pub correct_answers: Option<serde_json::Value>,
    pub correct_number: Option<f64>,
    pub numeric_tolerance: f64,
    pub default_points: f64,
}

macro_rules! question_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, section_id, kind, prompt, options, correct_options, correct_answers, \
             correct_number::float8 AS correct_number, numeric_tolerance::float8 AS numeric_tolerance, \
             default_points::float8 AS default_points FROM quiz_questions ",
            $rest
        )
    };
}

async fn fetch_question(conn: &mut PgConnection, id: Uuid) -> Result<Question, ApiError> {
    sqlx::query_as(question_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such question".into()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct QuestionBody {
    pub kind: String,
    pub prompt: String,
    /// Required for `mcq`/`multi_select`; ignored for other kinds.
    pub options: Option<Vec<QuestionOption>>,
    /// Option ids for `mcq`/`multi_select`; `["true"]`/`["false"]` for
    /// `true_false`; ignored for `short_answer`/`numeric`.
    pub correct_options: Option<Vec<String>>,
    /// Acceptable answers for `short_answer` (matched trimmed, case-insensitively).
    pub correct_answers: Option<Vec<String>>,
    pub correct_number: Option<f64>,
    #[serde(default)]
    pub numeric_tolerance: f64,
    #[serde(default = "default_points")]
    pub default_points: f64,
}

fn default_points() -> f64 {
    1.0
}

const TRUE_FALSE_OPTIONS: &[(&str, &str)] = &[("true", "True"), ("false", "False")];

struct ValidQuestion {
    options: Option<serde_json::Value>,
    correct_options: Option<serde_json::Value>,
    correct_answers: Option<serde_json::Value>,
    correct_number: Option<f64>,
    numeric_tolerance: f64,
}

fn validate_question(body: &QuestionBody) -> Result<ValidQuestion, ApiError> {
    if body.default_points <= 0.0 || !body.default_points.is_finite() {
        return Err(ApiError::Unprocessable(
            "default_points must be a positive number".into(),
        ));
    }
    match body.kind.as_str() {
        "mcq" | "multi_select" => {
            let options = body
                .options
                .as_ref()
                .filter(|options| options.len() >= 2)
                .ok_or_else(|| ApiError::Unprocessable("Give at least two options".into()))?;
            let ids: HashSet<&str> = options.iter().map(|o| o.id.as_str()).collect();
            if ids.len() != options.len() {
                return Err(ApiError::Unprocessable("Option ids must be unique".into()));
            }
            let correct = body
                .correct_options
                .as_ref()
                .filter(|c| !c.is_empty())
                .ok_or_else(|| {
                    ApiError::Unprocessable("Give at least one correct option".into())
                })?;
            if body.kind == "mcq" && correct.len() != 1 {
                return Err(ApiError::Unprocessable(
                    "mcq needs exactly one correct option".into(),
                ));
            }
            if !correct.iter().all(|c| ids.contains(c.as_str())) {
                return Err(ApiError::Unprocessable(
                    "correct_options must name given option ids".into(),
                ));
            }
            Ok(ValidQuestion {
                options: Some(json!(options)),
                correct_options: Some(json!(correct)),
                correct_answers: None,
                correct_number: None,
                numeric_tolerance: 0.0,
            })
        }
        "true_false" => {
            let correct = body
                .correct_options
                .as_ref()
                .filter(|c| c.len() == 1 && matches!(c[0].as_str(), "true" | "false"))
                .ok_or_else(|| {
                    ApiError::Unprocessable(
                        "true_false needs correct_options: [\"true\"] or [\"false\"]".into(),
                    )
                })?;
            let options: Vec<QuestionOption> = TRUE_FALSE_OPTIONS
                .iter()
                .map(|(id, text)| QuestionOption {
                    id: (*id).to_owned(),
                    text: (*text).to_owned(),
                })
                .collect();
            Ok(ValidQuestion {
                options: Some(json!(options)),
                correct_options: Some(json!(correct)),
                correct_answers: None,
                correct_number: None,
                numeric_tolerance: 0.0,
            })
        }
        "short_answer" => {
            let answers: Vec<String> = body
                .correct_answers
                .as_ref()
                .into_iter()
                .flatten()
                .map(|a| a.trim().to_owned())
                .filter(|a| !a.is_empty())
                .collect();
            if answers.is_empty() {
                return Err(ApiError::Unprocessable(
                    "Give at least one acceptable answer".into(),
                ));
            }
            Ok(ValidQuestion {
                options: None,
                correct_options: None,
                correct_answers: Some(json!(answers)),
                correct_number: None,
                numeric_tolerance: 0.0,
            })
        }
        "numeric" => {
            let value = body
                .correct_number
                .filter(|n| n.is_finite())
                .ok_or_else(|| ApiError::Unprocessable("Give correct_number".into()))?;
            if body.numeric_tolerance < 0.0 || !body.numeric_tolerance.is_finite() {
                return Err(ApiError::Unprocessable(
                    "numeric_tolerance must be 0 or more".into(),
                ));
            }
            Ok(ValidQuestion {
                options: None,
                correct_options: None,
                correct_answers: None,
                correct_number: Some(value),
                numeric_tolerance: body.numeric_tolerance,
            })
        }
        "essay" | "file_upload" => Ok(ValidQuestion {
            options: None,
            correct_options: None,
            correct_answers: None,
            correct_number: None,
            numeric_tolerance: 0.0,
        }),
        other => Err(ApiError::Unprocessable(format!(
            "Unknown question kind: {other}"
        ))),
    }
}

/// A section's question bank, oldest first.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/questions",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Questions", body = [Question]),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_questions(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<Question>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    require_manage(&access, &mut conn, section_id).await?;
    let questions = sqlx::query_as(question_select!(
        "WHERE section_id = $1 ORDER BY created_at"
    ))
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(questions))
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/questions",
    tag = "quizzes",
    security(("bearer" = [])),
    request_body = QuestionBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Created", body = Question),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid question", body = ProblemDetails)
    )
)]
async fn create_question(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<QuestionBody>,
) -> Result<(StatusCode, Json<Question>), ApiError> {
    let prompt = normalise_prompt(&body.prompt)?;
    let valid = validate_question(&body)?;
    let mut tx = access.db().begin().await?;
    require_manage(&access, &mut tx, section_id).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO quiz_questions \
         (id, section_id, kind, prompt, options, correct_options, correct_answers, \
          correct_number, numeric_tolerance, default_points) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(id)
    .bind(section_id)
    .bind(&body.kind)
    .bind(&prompt)
    .bind(&valid.options)
    .bind(&valid.correct_options)
    .bind(&valid.correct_answers)
    .bind(valid.correct_number)
    .bind(valid.numeric_tolerance)
    .bind(body.default_points)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz_question.created",
        "quiz_question",
        &id.to_string(),
        json!({ "section_id": section_id, "kind": body.kind }),
    )
    .await?;
    let question = fetch_question(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(question)))
}

#[utoipa::path(
    patch,
    path = "/v1/questions/{id}",
    tag = "quizzes",
    security(("bearer" = [])),
    request_body = QuestionBody,
    params(("id" = Uuid, Path, description = "Question id")),
    responses(
        (status = 200, description = "Updated", body = Question),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such question", body = ProblemDetails),
        (status = 422, description = "Invalid question", body = ProblemDetails)
    )
)]
async fn update_question(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<QuestionBody>,
) -> Result<Json<Question>, ApiError> {
    let prompt = normalise_prompt(&body.prompt)?;
    let valid = validate_question(&body)?;
    let mut tx = access.db().begin().await?;
    let current = fetch_question(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    sqlx::query(
        "UPDATE quiz_questions SET kind = $2, prompt = $3, options = $4, correct_options = $5, \
         correct_answers = $6, correct_number = $7, numeric_tolerance = $8, default_points = $9, \
         updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&body.kind)
    .bind(&prompt)
    .bind(&valid.options)
    .bind(&valid.correct_options)
    .bind(&valid.correct_answers)
    .bind(valid.correct_number)
    .bind(valid.numeric_tolerance)
    .bind(body.default_points)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz_question.updated",
        "quiz_question",
        &id.to_string(),
        json!({ "kind": body.kind }),
    )
    .await?;
    let question = fetch_question(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(question))
}

#[utoipa::path(
    delete,
    path = "/v1/questions/{id}",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Question id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such question", body = ProblemDetails),
        (status = 409, description = "The question is used in a quiz", body = ProblemDetails)
    )
)]
async fn delete_question(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = fetch_question(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    sqlx::query("DELETE FROM quiz_questions WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
                ApiError::Conflict("Remove the question from its quizzes first".into())
            }
            _ => ApiError::from(err),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz_question.deleted",
        "quiz_question",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ----------------------------------------------------------------- quizzes

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Quiz {
    pub id: Uuid,
    pub section_id: Uuid,
    pub title: String,
    pub instructions: Option<String>,
    pub due_at: Option<String>,
    pub time_limit_minutes: Option<i32>,
    pub max_attempts: Option<i32>,
    pub shuffle_questions: bool,
    pub allow_late: bool,
    pub published: bool,
    /// The assessment category this counts toward in the weighted
    /// gradebook, or `null` for uncategorised.
    pub category_id: Option<Uuid>,
}

macro_rules! quiz_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, section_id, title, instructions, to_json(due_at) #>> '{}' AS due_at, \
             time_limit_minutes, max_attempts, shuffle_questions, allow_late, published, \
             category_id FROM quizzes ",
            $rest
        )
    };
}

async fn fetch_quiz(conn: &mut PgConnection, id: Uuid) -> Result<Quiz, ApiError> {
    sqlx::query_as(quiz_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such quiz".into()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct QuizBody {
    pub title: String,
    pub instructions: Option<String>,
    /// RFC 3339; omit for no due date.
    pub due_at: Option<String>,
    pub time_limit_minutes: Option<i32>,
    /// Omit for unlimited attempts.
    pub max_attempts: Option<i32>,
    #[serde(default)]
    pub shuffle_questions: bool,
    #[serde(default = "super_true")]
    pub allow_late: bool,
    #[serde(default = "super_true")]
    pub published: bool,
    /// Must be one of the section's own categories, or omitted/`null` to
    /// leave it uncategorised.
    #[serde(default)]
    pub category_id: Option<Uuid>,
}

fn super_true() -> bool {
    true
}

fn validate_quiz(body: &QuizBody) -> Result<(), ApiError> {
    if let Some(minutes) = body.time_limit_minutes
        && minutes <= 0
    {
        return Err(ApiError::Unprocessable(
            "time_limit_minutes must be positive".into(),
        ));
    }
    if let Some(attempts) = body.max_attempts
        && attempts <= 0
    {
        return Err(ApiError::Unprocessable(
            "max_attempts must be positive".into(),
        ));
    }
    Ok(())
}

/// A section's quizzes, by due date then title. Unpublished ones are hidden
/// from anyone who can't manage them.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/quizzes",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Quizzes", body = [Quiz]),
        (status = 403, description = "Not enrolled and missing assessment.manage", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_quizzes(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<Quiz>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let manages = access.allows(keys::ASSESSMENT_MANAGE, &resource);
    if !manages && !is_enrolled(&mut conn, section_id, access.user_id()).await? {
        return Err(forbidden());
    }
    let quizzes = sqlx::query_as(quiz_select!(
        "WHERE section_id = $1 AND ($2 OR published) ORDER BY due_at NULLS LAST, title"
    ))
    .bind(section_id)
    .bind(manages)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(quizzes))
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/quizzes",
    tag = "quizzes",
    security(("bearer" = [])),
    request_body = QuizBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Created", body = Quiz),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid title, due date, time limit or max attempts", body = ProblemDetails)
    )
)]
async fn create_quiz(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<QuizBody>,
) -> Result<(StatusCode, Json<Quiz>), ApiError> {
    let title = normalise_title(&body.title)?;
    validate_quiz(&body)?;
    let mut tx = access.db().begin().await?;
    require_manage(&access, &mut tx, section_id).await?;
    crate::coursework::validate_category(&mut tx, section_id, body.category_id).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO quizzes \
         (id, section_id, title, instructions, due_at, time_limit_minutes, max_attempts, \
          shuffle_questions, allow_late, published, category_id) \
         VALUES ($1, $2, $3, $4, $5::timestamptz, $6, $7, $8, $9, $10, $11)",
    )
    .bind(id)
    .bind(section_id)
    .bind(&title)
    .bind(body.instructions.as_deref())
    .bind(&body.due_at)
    .bind(body.time_limit_minutes)
    .bind(body.max_attempts)
    .bind(body.shuffle_questions)
    .bind(body.allow_late)
    .bind(body.published)
    .bind(body.category_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(_) => ApiError::Unprocessable("Invalid due date".into()),
        _ => ApiError::from(err),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz.created",
        "quiz",
        &id.to_string(),
        json!({ "section_id": section_id, "title": title }),
    )
    .await?;
    let quiz = fetch_quiz(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(quiz)))
}

#[utoipa::path(
    patch,
    path = "/v1/quizzes/{id}",
    tag = "quizzes",
    security(("bearer" = [])),
    request_body = QuizBody,
    params(("id" = Uuid, Path, description = "Quiz id")),
    responses(
        (status = 200, description = "Updated", body = Quiz),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such quiz", body = ProblemDetails),
        (status = 422, description = "Invalid title, due date, time limit or max attempts", body = ProblemDetails)
    )
)]
async fn update_quiz(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<QuizBody>,
) -> Result<Json<Quiz>, ApiError> {
    let title = normalise_title(&body.title)?;
    validate_quiz(&body)?;
    let mut tx = access.db().begin().await?;
    let current = fetch_quiz(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    crate::coursework::validate_category(&mut tx, current.section_id, body.category_id).await?;
    sqlx::query(
        "UPDATE quizzes SET title = $2, instructions = $3, due_at = $4::timestamptz, \
         time_limit_minutes = $5, max_attempts = $6, shuffle_questions = $7, allow_late = $8, \
         published = $9, category_id = $10, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(body.instructions.as_deref())
    .bind(&body.due_at)
    .bind(body.time_limit_minutes)
    .bind(body.max_attempts)
    .bind(body.shuffle_questions)
    .bind(body.allow_late)
    .bind(body.published)
    .bind(body.category_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(_) => ApiError::Unprocessable("Invalid due date".into()),
        _ => ApiError::from(err),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz.updated",
        "quiz",
        &id.to_string(),
        json!({ "title": title, "published": body.published }),
    )
    .await?;
    let quiz = fetch_quiz(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(quiz))
}

#[utoipa::path(
    delete,
    path = "/v1/quizzes/{id}",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Quiz id")),
    responses(
        (status = 204, description = "Deleted, with its items and attempts"),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such quiz", body = ProblemDetails)
    )
)]
async fn delete_quiz(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = fetch_quiz(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    sqlx::query("DELETE FROM quizzes WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz.deleted",
        "quiz",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------- items

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct QuizItem {
    pub question_id: Uuid,
    pub kind: String,
    pub prompt: String,
    pub options: Option<serde_json::Value>,
    pub position: i32,
    pub points: f64,
}

macro_rules! quiz_item_select {
    ($rest:literal) => {
        concat!(
            "SELECT qi.question_id, qq.kind, qq.prompt, qq.options, qi.position, \
             qi.points::float8 AS points \
             FROM quiz_items qi JOIN quiz_questions qq ON qq.id = qi.question_id ",
            $rest
        )
    };
}

/// A quiz's questions in order, with their correct-answer data (manager
/// only — this is for building/reviewing the quiz, never shown to a student
/// taking it).
#[utoipa::path(
    get,
    path = "/v1/quizzes/{id}/items",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Quiz id")),
    responses(
        (status = 200, description = "Items", body = [QuizItem]),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such quiz", body = ProblemDetails)
    )
)]
async fn list_items(access: Access, Path(id): Path<Uuid>) -> Result<Json<Vec<QuizItem>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let quiz = fetch_quiz(&mut conn, id).await?;
    require_manage(&access, &mut conn, quiz.section_id).await?;
    let items = sqlx::query_as(quiz_item_select!(
        "WHERE qi.quiz_id = $1 ORDER BY qi.position"
    ))
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(items))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct QuizItemInput {
    pub question_id: Uuid,
    pub points: f64,
}

/// Replaces the quiz's whole question set in one call.
#[utoipa::path(
    put,
    path = "/v1/quizzes/{id}/items",
    tag = "quizzes",
    security(("bearer" = [])),
    request_body = [QuizItemInput],
    params(("id" = Uuid, Path, description = "Quiz id")),
    responses(
        (status = 200, description = "Replaced", body = [QuizItem]),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such quiz", body = ProblemDetails),
        (status = 422, description = "Empty set, a duplicate question, non-positive points, or a question from another section", body = ProblemDetails)
    )
)]
async fn set_items(
    access: Access,
    Path(id): Path<Uuid>,
    Json(items): Json<Vec<QuizItemInput>>,
) -> Result<Json<Vec<QuizItem>>, ApiError> {
    if items.is_empty() {
        return Err(ApiError::Unprocessable("Give at least one question".into()));
    }
    if items
        .iter()
        .any(|i| i.points <= 0.0 || !i.points.is_finite())
    {
        return Err(ApiError::Unprocessable(
            "Every item's points must be positive".into(),
        ));
    }
    let ids: HashSet<Uuid> = items.iter().map(|i| i.question_id).collect();
    if ids.len() != items.len() {
        return Err(ApiError::Unprocessable(
            "The same question was given twice".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let quiz = fetch_quiz(&mut tx, id).await?;
    require_manage(&access, &mut tx, quiz.section_id).await?;
    let matching: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM quiz_questions WHERE section_id = $1 AND id = ANY($2)",
    )
    .bind(quiz.section_id)
    .bind(items.iter().map(|i| i.question_id).collect::<Vec<_>>())
    .fetch_one(&mut *tx)
    .await?;
    if matching != items.len() as i64 {
        return Err(ApiError::Unprocessable(
            "Every question must be from this quiz's section".into(),
        ));
    }
    sqlx::query("DELETE FROM quiz_items WHERE quiz_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (position, item) in items.iter().enumerate() {
        sqlx::query(
            "INSERT INTO quiz_items (quiz_id, question_id, position, points) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(item.question_id)
        .bind(position as i32)
        .bind(item.points)
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz.items_set",
        "quiz",
        &id.to_string(),
        json!({ "question_count": items.len() }),
    )
    .await?;
    let saved = sqlx::query_as(quiz_item_select!(
        "WHERE qi.quiz_id = $1 ORDER BY qi.position"
    ))
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(saved))
}

// ---------------------------------------------------------------- attempts

#[derive(Debug, Serialize, ToSchema)]
pub struct AttemptQuestion {
    pub question_id: Uuid,
    pub kind: String,
    pub prompt: String,
    /// Never includes which option is correct.
    pub options: Option<serde_json::Value>,
    pub points: f64,
    /// Filled in once the attempt is graded. Always `null` for an `essay`
    /// or `file_upload` answer -- these have no single right answer, only
    /// a manually awarded `points_awarded` (also `null` until a manager
    /// grades it).
    pub correct: Option<bool>,
    pub points_awarded: Option<f64>,
    /// The student's own free-text answer, for `short_answer` and `essay`.
    pub text_answer: Option<String>,
    /// Whether a `file_upload` answer has a file attached.
    pub has_file: bool,
    /// A fresh presigned upload URL for a `file_upload` question -- only
    /// ever set in `submit_attempt`'s own response, never on a later read.
    pub upload_url: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Attempt {
    pub id: Uuid,
    pub quiz_id: Uuid,
    pub attempt_number: i32,
    pub started_at: String,
    pub submitted_at: Option<String>,
    pub late: bool,
    pub score: Option<f64>,
    pub max_score: Option<f64>,
    /// In `question_order`.
    pub questions: Vec<AttemptQuestion>,
}

#[derive(sqlx::FromRow)]
struct AttemptRow {
    id: Uuid,
    quiz_id: Uuid,
    student_user_id: Uuid,
    attempt_number: i32,
    question_order: serde_json::Value,
    started_at: String,
    submitted_at: Option<String>,
    late: bool,
    score: Option<f64>,
    max_score: Option<f64>,
}

macro_rules! attempt_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, quiz_id, student_user_id, attempt_number, question_order, \
             to_json(started_at) #>> '{}' AS started_at, \
             to_json(submitted_at) #>> '{}' AS submitted_at, late, \
             score::float8 AS score, max_score::float8 AS max_score FROM quiz_attempts ",
            $rest
        )
    };
}

async fn fetch_attempt_row(conn: &mut PgConnection, id: Uuid) -> Result<AttemptRow, ApiError> {
    sqlx::query_as(attempt_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such attempt".into()))
}

/// Builds the response view: questions in presented order, with per-question
/// grading once submitted. Options are always redacted of correct answers.
async fn view_attempt(conn: &mut PgConnection, row: AttemptRow) -> Result<Attempt, ApiError> {
    let order: Vec<Uuid> =
        serde_json::from_value(row.question_order).map_err(|err| ApiError::Internal(err.into()))?;
    let items: Vec<QuizItem> = sqlx::query_as(quiz_item_select!("WHERE qi.quiz_id = $1"))
        .bind(row.quiz_id)
        .fetch_all(&mut *conn)
        .await?;
    #[derive(sqlx::FromRow)]
    struct AnswerRow {
        question_id: Uuid,
        correct: Option<bool>,
        points_awarded: Option<f64>,
        text_answer: Option<String>,
        has_file: bool,
    }
    let answers: Vec<AnswerRow> = sqlx::query_as(
        "SELECT question_id, correct, points_awarded::float8 AS points_awarded, \
         text_answer, (storage_key IS NOT NULL) AS has_file \
         FROM quiz_answers WHERE attempt_id = $1",
    )
    .bind(row.id)
    .fetch_all(&mut *conn)
    .await?;
    let questions = order
        .into_iter()
        .filter_map(|question_id| {
            let item = items.iter().find(|i| i.question_id == question_id)?;
            let answer = answers.iter().find(|a| a.question_id == question_id);
            Some(AttemptQuestion {
                question_id,
                kind: item.kind.clone(),
                prompt: item.prompt.clone(),
                options: item.options.clone(),
                points: item.points,
                correct: answer.and_then(|a| a.correct),
                points_awarded: answer.and_then(|a| a.points_awarded),
                text_answer: answer.and_then(|a| a.text_answer.clone()),
                has_file: answer.is_some_and(|a| a.has_file),
                upload_url: None,
            })
        })
        .collect();
    Ok(Attempt {
        id: row.id,
        quiz_id: row.quiz_id,
        attempt_number: row.attempt_number,
        started_at: row.started_at,
        submitted_at: row.submitted_at,
        late: row.late,
        score: row.score,
        max_score: row.max_score,
        questions,
    })
}

/// Starts a new attempt, or returns the caller's own attempt already in
/// progress rather than starting a second one.
#[utoipa::path(
    post,
    path = "/v1/quizzes/{id}/attempts",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Quiz id")),
    responses(
        (status = 201, description = "Started (or resumed)", body = Attempt),
        (status = 403, description = "Not actively enrolled in the section", body = ProblemDetails),
        (status = 404, description = "No such quiz", body = ProblemDetails),
        (status = 409, description = "No attempts left, or the quiz has no questions yet", body = ProblemDetails)
    )
)]
async fn start_attempt(
    access: Access,
    Path(quiz_id): Path<Uuid>,
) -> Result<(StatusCode, Json<Attempt>), ApiError> {
    let mut tx = access.db().begin().await?;
    let quiz = fetch_quiz(&mut tx, quiz_id).await?;
    if !is_enrolled(&mut tx, quiz.section_id, access.user_id()).await? {
        return Err(forbidden());
    }

    // Serialises concurrent attempt-starts for this student on this quiz.
    sqlx::query("SELECT 1 FROM quizzes WHERE id = $1 FOR UPDATE")
        .bind(quiz_id)
        .execute(&mut *tx)
        .await?;
    let existing: Vec<AttemptRow> = sqlx::query_as(attempt_select!(
        "WHERE quiz_id = $1 AND student_user_id = $2 ORDER BY attempt_number DESC"
    ))
    .bind(quiz_id)
    .bind(access.user_id())
    .fetch_all(&mut *tx)
    .await?;
    if let Some(in_progress) = existing.iter().find(|a| a.submitted_at.is_none()) {
        let id = in_progress.id;
        let attempt_row = fetch_attempt_row(&mut tx, id).await?;
        let attempt = view_attempt(&mut tx, attempt_row).await?;
        tx.commit().await?;
        return Ok((StatusCode::CREATED, Json(attempt)));
    }
    if let Some(max) = quiz.max_attempts
        && existing.len() as i32 >= max
    {
        return Err(ApiError::Conflict("No attempts left for this quiz".into()));
    }

    let question_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT question_id FROM quiz_items WHERE quiz_id = $1 ORDER BY position",
    )
    .bind(quiz_id)
    .fetch_all(&mut *tx)
    .await?;
    if question_ids.is_empty() {
        return Err(ApiError::Conflict("This quiz has no questions yet".into()));
    }
    let mut order = question_ids;
    if quiz.shuffle_questions {
        order.shuffle(&mut rand::rng());
    }

    let id = new_id();
    sqlx::query(
        "INSERT INTO quiz_attempts (id, quiz_id, student_user_id, attempt_number, question_order) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(quiz_id)
    .bind(access.user_id())
    .bind(existing.len() as i32 + 1)
    .bind(json!(order))
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz_attempt.started",
        "quiz",
        &quiz_id.to_string(),
        json!({ "attempt_id": id }),
    )
    .await?;
    let attempt_row = fetch_attempt_row(&mut tx, id).await?;
    let attempt = view_attempt(&mut tx, attempt_row).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(attempt)))
}

/// Requires the attempt belongs to the caller, or the caller manages the
/// quiz's section.
async fn attempt_access(
    access: &Access,
    conn: &mut PgConnection,
    row: &AttemptRow,
) -> Result<(), ApiError> {
    if row.student_user_id == access.user_id() {
        return Ok(());
    }
    let quiz = fetch_quiz(conn, row.quiz_id).await?;
    let resource = section_resource(conn, quiz.section_id).await?;
    if access.allows(keys::ASSESSMENT_MANAGE, &resource) {
        return Ok(());
    }
    Err(forbidden())
}

#[utoipa::path(
    get,
    path = "/v1/attempts/{id}",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Attempt id")),
    responses(
        (status = 200, description = "The attempt", body = Attempt),
        (status = 403, description = "Not this attempt's student, and missing assessment.manage", body = ProblemDetails),
        (status = 404, description = "No such attempt", body = ProblemDetails)
    )
)]
async fn get_attempt(access: Access, Path(id): Path<Uuid>) -> Result<Json<Attempt>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let row = fetch_attempt_row(&mut conn, id).await?;
    attempt_access(&access, &mut conn, &row).await?;
    Ok(Json(view_attempt(&mut conn, row).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AnswerInput {
    pub question_id: Uuid,
    pub selected_options: Option<Vec<String>>,
    /// Also the free-text answer for an `essay` question.
    pub text_answer: Option<String>,
    pub number_answer: Option<f64>,
    /// A `file_upload` answer's file; all three must be given together, or
    /// none at all.
    pub file_name: Option<String>,
    pub content_type: Option<String>,
    pub file_size: Option<i64>,
}

/// Whether an answer matches a question's stored key. Nothing usable
/// submitted for that question counts as wrong, not an error.
fn grade(question: &Question, answer: Option<&AnswerInput>) -> bool {
    match question.kind.as_str() {
        "mcq" | "true_false" => {
            let correct: Vec<String> = question
                .correct_options
                .as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let selected = answer.and_then(|a| a.selected_options.as_ref());
            selected.is_some_and(|s| s.len() == 1 && correct.len() == 1 && s[0] == correct[0])
        }
        "multi_select" => {
            let correct: HashSet<String> = question
                .correct_options
                .as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let selected: HashSet<String> = answer
                .and_then(|a| a.selected_options.clone())
                .unwrap_or_default()
                .into_iter()
                .collect();
            !correct.is_empty() && selected == correct
        }
        "short_answer" => {
            let accepted: Vec<String> = question
                .correct_answers
                .as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let given = answer
                .and_then(|a| a.text_answer.as_deref())
                .map(|t| t.trim().to_lowercase());
            given.is_some_and(|given| accepted.iter().any(|a| a.trim().to_lowercase() == given))
        }
        "numeric" => {
            match (
                question.correct_number,
                answer.and_then(|a| a.number_answer),
            ) {
                (Some(correct), Some(given)) => {
                    (given - correct).abs() <= question.numeric_tolerance
                }
                _ => false,
            }
        }
        _ => false,
    }
}

#[utoipa::path(
    put,
    path = "/v1/attempts/{id}/submit",
    tag = "quizzes",
    security(("bearer" = [])),
    request_body = [AnswerInput],
    params(("id" = Uuid, Path, description = "Attempt id")),
    responses(
        (status = 200, description = "Graded (an essay/file-upload answer is left pending review)", body = Attempt),
        (status = 403, description = "Not this attempt's student", body = ProblemDetails),
        (status = 404, description = "No such attempt", body = ProblemDetails),
        (status = 409, description = "Already submitted, or past due and late submissions aren't accepted", body = ProblemDetails),
        (status = 422, description = "Invalid file_upload metadata", body = ProblemDetails)
    )
)]
async fn submit_attempt(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(answers): Json<Vec<AnswerInput>>,
) -> Result<Json<Attempt>, ApiError> {
    let mut tx = access.db().begin().await?;
    let row = fetch_attempt_row(&mut tx, id).await?;
    if row.student_user_id != access.user_id() {
        return Err(forbidden());
    }
    if row.submitted_at.is_some() {
        return Err(ApiError::Conflict(
            "This attempt was already submitted".into(),
        ));
    }
    let quiz = fetch_quiz(&mut tx, row.quiz_id).await?;

    let past_due: bool = sqlx::query_scalar(
        "SELECT ($1::timestamptz IS NOT NULL AND now() > $1::timestamptz) \
         OR ($2::int IS NOT NULL AND now() > $3::timestamptz + make_interval(mins => $2))",
    )
    .bind(&quiz.due_at)
    .bind(quiz.time_limit_minutes)
    .bind(&row.started_at)
    .fetch_one(&mut *tx)
    .await?;
    if past_due && !quiz.allow_late {
        return Err(ApiError::Conflict(
            "This quiz doesn't accept late submissions".into(),
        ));
    }

    let items: Vec<(Uuid, f64)> = sqlx::query_as(
        "SELECT question_id, points::float8 AS points FROM quiz_items WHERE quiz_id = $1",
    )
    .bind(row.quiz_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut total = 0.0;
    let max_score: f64 = items.iter().map(|(_, points)| points).sum();
    let mut upload_urls: HashMap<Uuid, String> = HashMap::new();
    for (question_id, points) in &items {
        let question = fetch_question(&mut tx, *question_id).await?;
        let answer = answers.iter().find(|a| a.question_id == *question_id);
        if matches!(question.kind.as_str(), "essay" | "file_upload") {
            // Pending review: no auto-grading, `points_awarded` stays
            // `NULL` until a manager scores it.
            let text_answer = (question.kind == "essay")
                .then(|| answer.and_then(|a| a.text_answer.as_deref()))
                .flatten()
                .map(str::trim)
                .filter(|t| !t.is_empty());
            let file = match question.kind.as_str() {
                "file_upload" => match answer {
                    Some(a) => match (&a.file_name, &a.content_type, a.file_size) {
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
                                "file_name, content_type and file_size must all be given together"
                                    .into(),
                            ));
                        }
                    },
                    None => None,
                },
                _ => None,
            };
            let (storage_key, file_name, file_size, content_type) = match &file {
                None => (None, None, None, None),
                Some((file_name, content_type, file_size)) => {
                    let key = format!(
                        "sections/{}/quiz-answers/{id}/{question_id}/{}",
                        quiz.section_id,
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
                    upload_urls.insert(*question_id, url);
                    (
                        Some(key),
                        Some(file_name.clone()),
                        Some(*file_size),
                        Some(content_type.clone()),
                    )
                }
            };
            sqlx::query(
                "INSERT INTO quiz_answers \
                 (attempt_id, question_id, text_answer, storage_key, file_name, file_size, content_type) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(id)
            .bind(question_id)
            .bind(text_answer)
            .bind(&storage_key)
            .bind(&file_name)
            .bind(file_size)
            .bind(&content_type)
            .execute(&mut *tx)
            .await?;
            continue;
        }
        let correct = grade(&question, answer);
        // The question's own default_points is just the bank starting
        // value; grading always awards this quiz's own item points.
        let awarded = if correct { *points } else { 0.0 };
        total += awarded;
        sqlx::query(
            "INSERT INTO quiz_answers \
             (attempt_id, question_id, selected_options, text_answer, number_answer, correct, points_awarded) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(question_id)
        .bind(answer.and_then(|a| a.selected_options.clone()).map(|o| json!(o)))
        .bind(answer.and_then(|a| a.text_answer.clone()))
        .bind(answer.and_then(|a| a.number_answer))
        .bind(correct)
        .bind(awarded)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query(
        "UPDATE quiz_attempts SET submitted_at = now(), late = $2, score = $3, max_score = $4 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(past_due)
    .bind(total)
    .bind(max_score)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz_attempt.submitted",
        "quiz",
        &row.quiz_id.to_string(),
        json!({ "attempt_id": id, "score": total, "max_score": max_score }),
    )
    .await?;
    let attempt_row = fetch_attempt_row(&mut tx, id).await?;
    let mut attempt = view_attempt(&mut tx, attempt_row).await?;
    for question in &mut attempt.questions {
        question.upload_url = upload_urls.remove(&question.question_id);
    }
    tx.commit().await?;
    Ok(Json(attempt))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AttemptSummary {
    pub id: Uuid,
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    pub attempt_number: i32,
    pub submitted_at: Option<String>,
    pub late: bool,
    pub score: Option<f64>,
    pub max_score: Option<f64>,
    /// Whether this attempt has a submitted `essay`/`file_upload` answer
    /// still awaiting a manual grade.
    pub needs_grading: bool,
}

macro_rules! attempt_summary_select {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.student_user_id, st.student_id, u.display_name, a.attempt_number, \
             to_json(a.submitted_at) #>> '{}' AS submitted_at, a.late, \
             a.score::float8 AS score, a.max_score::float8 AS max_score, \
             EXISTS ( \
                 SELECT 1 FROM quiz_answers qa JOIN quiz_questions qq ON qq.id = qa.question_id \
                 WHERE qa.attempt_id = a.id AND qq.kind IN ('essay', 'file_upload') \
                   AND qa.points_awarded IS NULL \
             ) AS needs_grading \
             FROM quiz_attempts a \
             JOIN students st ON st.user_id = a.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

/// Every student's attempts at a quiz, by student ID then attempt number.
#[utoipa::path(
    get,
    path = "/v1/quizzes/{id}/attempts",
    tag = "quizzes",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Quiz id")),
    responses(
        (status = 200, description = "Attempts", body = [AttemptSummary]),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such quiz", body = ProblemDetails)
    )
)]
async fn list_attempts(
    access: Access,
    Path(quiz_id): Path<Uuid>,
) -> Result<Json<Vec<AttemptSummary>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let quiz = fetch_quiz(&mut conn, quiz_id).await?;
    require_manage(&access, &mut conn, quiz.section_id).await?;
    let attempts = sqlx::query_as(attempt_summary_select!(
        "WHERE a.quiz_id = $1 ORDER BY st.student_id, a.attempt_number"
    ))
    .bind(quiz_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(attempts))
}

// ------------------------------------------------- manual (essay/file) grading

#[derive(Debug, Deserialize, ToSchema)]
pub struct GradeAnswerBody {
    pub points_awarded: f64,
}

/// Manually grades one `essay`/`file_upload` answer within an already-
/// submitted attempt, then recomputes the attempt's own `score` as the sum
/// of every one of its answers' `points_awarded` (an ungraded one still
/// counts as 0 until it's graded too).
#[utoipa::path(
    patch,
    path = "/v1/attempts/{attempt_id}/answers/{question_id}/grade",
    tag = "quizzes",
    security(("bearer" = [])),
    request_body = GradeAnswerBody,
    params(
        ("attempt_id" = Uuid, Path, description = "Attempt id"),
        ("question_id" = Uuid, Path, description = "Question id")
    ),
    responses(
        (status = 200, description = "Graded", body = Attempt),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such attempt, question, or answer", body = ProblemDetails),
        (status = 422, description = "The question isn't essay/file_upload, the attempt isn't submitted yet, or points_awarded is out of range", body = ProblemDetails)
    )
)]
async fn grade_answer(
    access: Access,
    Path((attempt_id, question_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<GradeAnswerBody>,
) -> Result<Json<Attempt>, ApiError> {
    let mut tx = access.db().begin().await?;
    let row = fetch_attempt_row(&mut tx, attempt_id).await?;
    let quiz = fetch_quiz(&mut tx, row.quiz_id).await?;
    let resource = section_resource(&mut tx, quiz.section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;
    if row.submitted_at.is_none() {
        return Err(ApiError::Unprocessable(
            "This attempt hasn't been submitted yet".into(),
        ));
    }
    let question = fetch_question(&mut tx, question_id).await?;
    if !matches!(question.kind.as_str(), "essay" | "file_upload") {
        return Err(ApiError::Unprocessable(
            "Only essay/file_upload answers are manually graded".into(),
        ));
    }
    let points: Option<f64> = sqlx::query_scalar(
        "SELECT points::float8 FROM quiz_items WHERE quiz_id = $1 AND question_id = $2",
    )
    .bind(row.quiz_id)
    .bind(question_id)
    .fetch_optional(&mut *tx)
    .await?;
    let points =
        points.ok_or_else(|| ApiError::NotFound("No such question in this quiz".into()))?;
    if !(0.0..=points).contains(&body.points_awarded) || !body.points_awarded.is_finite() {
        return Err(ApiError::Unprocessable(format!(
            "points_awarded must be 0–{points}"
        )));
    }
    let updated = sqlx::query(
        "UPDATE quiz_answers SET points_awarded = $3 WHERE attempt_id = $1 AND question_id = $2",
    )
    .bind(attempt_id)
    .bind(question_id)
    .bind(body.points_awarded)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such answer".into()));
    }
    let total: f64 = sqlx::query_scalar(
        "SELECT coalesce(sum(points_awarded), 0)::float8 FROM quiz_answers WHERE attempt_id = $1",
    )
    .bind(attempt_id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("UPDATE quiz_attempts SET score = $2 WHERE id = $1")
        .bind(attempt_id)
        .bind(total)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "quiz_answer.graded",
        "quiz_attempt",
        &attempt_id.to_string(),
        json!({ "question_id": question_id, "points_awarded": body.points_awarded }),
    )
    .await?;
    let attempt_row = fetch_attempt_row(&mut tx, attempt_id).await?;
    let attempt = view_attempt(&mut tx, attempt_row).await?;
    tx.commit().await?;
    Ok(Json(attempt))
}

/// A short-lived URL to download a `file_upload` answer's file. The
/// owning student, or anyone with `assessment.manage`/`grade.edit` for the
/// section -- the same reach `coursework.rs`'s own submission download has.
#[utoipa::path(
    get,
    path = "/v1/attempts/{attempt_id}/answers/{question_id}/download",
    tag = "quizzes",
    security(("bearer" = [])),
    params(
        ("attempt_id" = Uuid, Path, description = "Attempt id"),
        ("question_id" = Uuid, Path, description = "Question id")
    ),
    responses(
        (status = 200, description = "Download URL", body = crate::coursework::DownloadUrl),
        (status = 403, description = "Not this attempt's student, and missing assessment.manage or grade.edit", body = ProblemDetails),
        (status = 404, description = "No such answer, or it has no file", body = ProblemDetails)
    )
)]
async fn download_answer_file(
    State(state): State<AppState>,
    access: Access,
    Path((attempt_id, question_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<crate::coursework::DownloadUrl>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let row = fetch_attempt_row(&mut conn, attempt_id).await?;
    if row.student_user_id != access.user_id() {
        let quiz = fetch_quiz(&mut conn, row.quiz_id).await?;
        let resource = section_resource(&mut conn, quiz.section_id).await?;
        if !access.allows(keys::ASSESSMENT_MANAGE, &resource)
            && !access.allows(keys::GRADE_EDIT, &resource)
        {
            return Err(forbidden());
        }
    }
    let key: Option<String> = sqlx::query_scalar(
        "SELECT storage_key FROM quiz_answers \
         WHERE attempt_id = $1 AND question_id = $2 AND storage_key IS NOT NULL",
    )
    .bind(attempt_id)
    .bind(question_id)
    .fetch_optional(&mut *conn)
    .await?;
    let key = key.ok_or_else(|| ApiError::NotFound("No such answer, or it has no file".into()))?;
    let bucket = bucket_name(&state, &access);
    let url = mlms_storage::presign_download(&state.storage, &bucket, &key, DOWNLOAD_URL_TTL)
        .await
        .map_err(ApiError::Internal)?;
    Ok(Json(crate::coursework::DownloadUrl {
        url,
        expires_in: DOWNLOAD_URL_TTL.as_secs(),
    }))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MyQuiz {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub quiz: Quiz,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    /// The student's best score so far, if they've submitted an attempt.
    pub best_score: Option<f64>,
    pub attempts_used: i32,
}

/// The signed-in student's quizzes across their active enrolments, by due
/// date (empty for other accounts).
#[utoipa::path(
    get,
    path = "/v1/me/quizzes",
    tag = "quizzes",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Quizzes", body = [MyQuiz])
    )
)]
async fn my_quizzes(access: Access) -> Result<Json<Vec<MyQuiz>>, ApiError> {
    let quizzes = sqlx::query_as(
        "SELECT q.id, q.section_id, q.title, q.instructions, \
         to_json(q.due_at) #>> '{}' AS due_at, q.time_limit_minutes, q.max_attempts, \
         q.shuffle_questions, q.allow_late, q.published, q.category_id, \
         sec.code AS section_code, c.code AS course_code, c.title AS course_title, \
         (SELECT max(a.score::float8) FROM quiz_attempts a \
          WHERE a.quiz_id = q.id AND a.student_user_id = e.student_user_id \
            AND a.submitted_at IS NOT NULL) AS best_score, \
         (SELECT count(*)::int FROM quiz_attempts a \
          WHERE a.quiz_id = q.id AND a.student_user_id = e.student_user_id) AS attempts_used \
         FROM quizzes q \
         JOIN enrollments e ON e.section_id = q.section_id \
         JOIN sections sec ON sec.id = q.section_id \
         JOIN course_offerings o ON o.id = sec.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE e.student_user_id = $1 AND e.status = 'active' AND q.published \
         ORDER BY q.due_at NULLS LAST, q.title",
    )
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(quizzes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(kind: &str) -> Question {
        Question {
            id: Uuid::now_v7(),
            section_id: Uuid::now_v7(),
            kind: kind.to_owned(),
            prompt: "?".into(),
            options: None,
            correct_options: None,
            correct_answers: None,
            correct_number: None,
            numeric_tolerance: 0.0,
            default_points: 4.0,
        }
    }

    fn answer(selected: Option<&[&str]>, text: Option<&str>, number: Option<f64>) -> AnswerInput {
        AnswerInput {
            question_id: Uuid::now_v7(),
            selected_options: selected.map(|s| s.iter().map(|s| (*s).to_owned()).collect()),
            text_answer: text.map(str::to_owned),
            number_answer: number,
            file_name: None,
            content_type: None,
            file_size: None,
        }
    }

    #[test]
    fn mcq_needs_exactly_the_correct_option() {
        let mut q = question("mcq");
        q.correct_options = Some(json!(["b"]));
        assert!(grade(&q, Some(&answer(Some(&["b"]), None, None))));
        assert!(!grade(&q, Some(&answer(Some(&["a"]), None, None))));
        assert!(!grade(&q, None));
    }

    #[test]
    fn multi_select_needs_the_exact_set() {
        let mut q = question("multi_select");
        q.correct_options = Some(json!(["a", "c"]));
        assert!(grade(&q, Some(&answer(Some(&["c", "a"]), None, None))));
        assert!(!grade(&q, Some(&answer(Some(&["a"]), None, None))));
        assert!(!grade(
            &q,
            Some(&answer(Some(&["a", "b", "c"]), None, None))
        ));
    }

    #[test]
    fn short_answer_matches_case_insensitively() {
        let mut q = question("short_answer");
        q.correct_answers = Some(json!(["Paris", "paris, france"]));
        assert!(grade(&q, Some(&answer(None, Some(" PARIS "), None))));
        assert!(!grade(&q, Some(&answer(None, Some("London"), None))));
    }

    #[test]
    fn numeric_allows_a_tolerance() {
        let mut q = question("numeric");
        q.correct_number = Some(9.81);
        q.numeric_tolerance = 0.02;
        assert!(grade(&q, Some(&answer(None, None, Some(9.82)))));
        assert!(!grade(&q, Some(&answer(None, None, Some(9.9)))));
    }

    #[test]
    fn true_false_is_a_single_choice() {
        let mut q = question("true_false");
        q.correct_options = Some(json!(["true"]));
        assert!(grade(&q, Some(&answer(Some(&["true"]), None, None))));
        assert!(!grade(&q, Some(&answer(Some(&["false"]), None, None))));
    }

    #[test]
    fn essay_and_file_upload_never_auto_grade() {
        assert!(!grade(
            &question("essay"),
            Some(&answer(None, Some("A long essay."), None))
        ));
        assert!(!grade(&question("file_upload"), None));
    }

    #[test]
    fn essay_and_file_upload_questions_are_valid_with_no_answer_key() {
        for kind in ["essay", "file_upload"] {
            let body = QuestionBody {
                kind: kind.to_owned(),
                prompt: "Explain.".into(),
                options: None,
                correct_options: None,
                correct_answers: None,
                correct_number: None,
                numeric_tolerance: 0.0,
                default_points: 10.0,
            };
            assert!(validate_question(&body).is_ok(), "{kind}");
        }
    }
}
