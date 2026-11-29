//! Rubric-structured grading (PLAN.md §6: "rubric
//! grading", the other half of `feedback with annotations` living in
//! `coursework.rs` itself, next to the `Submission` type an annotation
//! anchors to). An assignment's rubric is optional and 1:1 with it; once it
//! exists, `coursework::grade_submission`'s own plain-score `PATCH` refuses
//! and this module's own `PUT .../rubric-scores` is the only way to grade
//! that assignment -- one authoritative grading path per assignment, never
//! two that could disagree.
//!
//! A rubric is locked (no further `PUT`/`DELETE`) the moment any submission
//! has actually been scored against it: editing criteria out from under an
//! already-graded submission would silently orphan
//! `submission_criterion_scores` rows via their own `ON DELETE CASCADE`,
//! which is a worse failure mode than just refusing the edit outright.

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::keys;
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
use crate::coursework;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_rubric, put_rubric, delete_rubric))
        .routes(routes!(get_rubric_scores, put_rubric_scores))
}

/// A rubric allows at most this many criteria.
const MAX_CRITERIA: usize = 20;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RubricCriterion {
    pub id: Uuid,
    pub title: String,
    pub description: Option<String>,
    pub max_points: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Rubric {
    pub id: Uuid,
    pub assignment_id: Uuid,
    pub title: String,
    /// In display/scoring order.
    pub criteria: Vec<RubricCriterion>,
}

async fn fetch_rubric(
    conn: &mut PgConnection,
    assignment_id: Uuid,
) -> Result<Option<Rubric>, ApiError> {
    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, title FROM assignment_rubrics WHERE assignment_id = $1")
            .bind(assignment_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((id, title)) = row else {
        return Ok(None);
    };
    let criteria = sqlx::query_as(
        "SELECT id, title, description, max_points::float8 AS max_points \
         FROM rubric_criteria WHERE rubric_id = $1 ORDER BY position",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Some(Rubric {
        id,
        assignment_id,
        title,
        criteria,
    }))
}

/// Whether any submission has actually been scored against this
/// assignment's rubric.
async fn rubric_in_use(conn: &mut PgConnection, assignment_id: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM submission_criterion_scores scs \
             JOIN rubric_criteria rc ON rc.id = scs.criterion_id \
             JOIN assignment_rubrics r ON r.id = rc.rubric_id \
             WHERE r.assignment_id = $1 \
         )",
    )
    .bind(assignment_id)
    .fetch_one(&mut *conn)
    .await?)
}

fn locked_conflict() -> ApiError {
    ApiError::Conflict(
        "This rubric has already graded a submission and can no longer be edited".into(),
    )
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RubricCriterionInput {
    pub title: String,
    pub description: Option<String>,
    #[schema(example = 10.0)]
    pub max_points: f64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RubricBody {
    pub title: String,
    pub criteria: Vec<RubricCriterionInput>,
}

/// Validates the body and returns its normalised title.
fn validate_rubric_body(body: &RubricBody) -> Result<String, ApiError> {
    let title = coursework::normalise_title(&body.title)?;
    if body.criteria.is_empty() || body.criteria.len() > MAX_CRITERIA {
        return Err(ApiError::Unprocessable(format!(
            "A rubric needs 1–{MAX_CRITERIA} criteria"
        )));
    }
    for criterion in &body.criteria {
        coursework::normalise_title(&criterion.title)?;
        if !(criterion.max_points > 0.0 && criterion.max_points.is_finite()) {
            return Err(ApiError::Unprocessable(
                "Each criterion's max_points must be a positive number".into(),
            ));
        }
    }
    Ok(title)
}

/// An assignment's rubric, or `null` if it's plain point-graded. Viewable by
/// anyone who can view the assignment, including students, so they know
/// how they'll be graded before submitting.
#[utoipa::path(
    get,
    path = "/v1/assignments/{id}/rubric",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 200, description = "The rubric, or null", body = Option<Rubric>),
        (status = 403, description = "Not enrolled and missing assessment.manage or grade.edit", body = ProblemDetails),
        (status = 404, description = "No such assignment", body = ProblemDetails)
    )
)]
async fn get_rubric(
    access: Access,
    Path(assignment_id): Path<Uuid>,
) -> Result<Json<Option<Rubric>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let assignment = coursework::fetch_assignment(&mut conn, assignment_id).await?;
    let resource = section_resource(&mut conn, assignment.section_id).await?;
    let manages = access.allows(keys::ASSESSMENT_MANAGE, &resource)
        || access.allows(keys::GRADE_EDIT, &resource);
    if !manages && !coursework::can_view(&access, &mut conn, assignment.section_id).await? {
        return Err(coursework::forbidden());
    }
    Ok(Json(fetch_rubric(&mut conn, assignment_id).await?))
}

/// Creates the assignment's rubric, or wholesale-replaces it (title and the
/// full criteria list) while it's still unused. Sets the assignment's own
/// `max_points` to the sum of the criteria's, since that's now what a full
/// score means.
#[utoipa::path(
    put,
    path = "/v1/assignments/{id}/rubric",
    tag = "assessments",
    security(("bearer" = [])),
    request_body = RubricBody,
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 200, description = "Saved", body = Rubric),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such assignment", body = ProblemDetails),
        (status = 409, description = "Already used to grade a submission", body = ProblemDetails),
        (status = 422, description = "Invalid title or criteria", body = ProblemDetails)
    )
)]
async fn put_rubric(
    access: Access,
    Path(assignment_id): Path<Uuid>,
    Json(body): Json<RubricBody>,
) -> Result<Json<Rubric>, ApiError> {
    let title = validate_rubric_body(&body)?;
    let mut tx = access.db().begin().await?;
    let assignment = coursework::fetch_assignment(&mut tx, assignment_id).await?;
    coursework::require_manage(&access, &mut tx, assignment.section_id).await?;
    if rubric_in_use(&mut tx, assignment_id).await? {
        return Err(locked_conflict());
    }
    let existing_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM assignment_rubrics WHERE assignment_id = $1")
            .bind(assignment_id)
            .fetch_optional(&mut *tx)
            .await?;
    let rubric_id = existing_id.unwrap_or_else(new_id);
    sqlx::query(
        "INSERT INTO assignment_rubrics (id, assignment_id, title) VALUES ($1, $2, $3) \
         ON CONFLICT (assignment_id) DO UPDATE SET title = $3, updated_at = now()",
    )
    .bind(rubric_id)
    .bind(assignment_id)
    .bind(&title)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM rubric_criteria WHERE rubric_id = $1")
        .bind(rubric_id)
        .execute(&mut *tx)
        .await?;
    let mut total_points = 0.0;
    for (position, criterion) in body.criteria.iter().enumerate() {
        let criterion_title = coursework::normalise_title(&criterion.title)?;
        let description = criterion
            .description
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());
        total_points += criterion.max_points;
        sqlx::query(
            "INSERT INTO rubric_criteria (id, rubric_id, title, description, max_points, position) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(new_id())
        .bind(rubric_id)
        .bind(criterion_title)
        .bind(description)
        .bind(criterion.max_points)
        .bind(position as i16)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE assignments SET max_points = $2, updated_at = now() WHERE id = $1")
        .bind(assignment_id)
        .bind(total_points)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "rubric.saved",
        "assignment",
        &assignment_id.to_string(),
        json!({ "criteria": body.criteria.len(), "max_points": total_points }),
    )
    .await?;
    let rubric = fetch_rubric(&mut tx, assignment_id)
        .await?
        .expect("just inserted");
    tx.commit().await?;
    Ok(Json(rubric))
}

/// Removes the assignment's rubric, reverting it to plain point grading.
/// The assignment's own `max_points` is left as-is; adjust it separately if
/// needed.
#[utoipa::path(
    delete,
    path = "/v1/assignments/{id}/rubric",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Assignment id")),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such assignment, or it has no rubric", body = ProblemDetails),
        (status = 409, description = "Already used to grade a submission", body = ProblemDetails)
    )
)]
async fn delete_rubric(
    access: Access,
    Path(assignment_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let assignment = coursework::fetch_assignment(&mut tx, assignment_id).await?;
    coursework::require_manage(&access, &mut tx, assignment.section_id).await?;
    if rubric_in_use(&mut tx, assignment_id).await? {
        return Err(locked_conflict());
    }
    let deleted = sqlx::query("DELETE FROM assignment_rubrics WHERE assignment_id = $1")
        .bind(assignment_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound("This assignment has no rubric".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "rubric.deleted",
        "assignment",
        &assignment_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CriterionScore {
    pub criterion_id: Uuid,
    pub criterion_title: String,
    pub max_points: f64,
    pub points: f64,
    pub comment: Option<String>,
}

/// A submission's per-criterion scores, once graded (empty before then —
/// the rubric's own criteria are visible via `GET .../rubric` regardless).
/// Viewable by the submitting student or anyone with `assessment.manage`/
/// `grade.edit` for the section.
#[utoipa::path(
    get,
    path = "/v1/submissions/{id}/rubric-scores",
    tag = "assessments",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 200, description = "Per-criterion scores", body = [CriterionScore]),
        (status = 403, description = "Not the submitting student, and missing assessment.manage or grade.edit", body = ProblemDetails),
        (status = 404, description = "No such submission", body = ProblemDetails)
    )
)]
async fn get_rubric_scores(
    access: Access,
    Path(submission_id): Path<Uuid>,
) -> Result<Json<Vec<CriterionScore>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let submission = coursework::fetch_submission(&mut conn, submission_id).await?;
    let assignment = coursework::fetch_assignment(&mut conn, submission.assignment_id).await?;
    let owns = submission.student_user_id == access.user_id();
    let resource = section_resource(&mut conn, assignment.section_id).await?;
    let manages = access.allows(keys::ASSESSMENT_MANAGE, &resource)
        || access.allows(keys::GRADE_EDIT, &resource);
    if !owns && !manages {
        return Err(coursework::forbidden());
    }
    let scores = sqlx::query_as(
        "SELECT rc.id AS criterion_id, rc.title AS criterion_title, \
         rc.max_points::float8 AS max_points, scs.points::float8 AS points, scs.comment \
         FROM submission_criterion_scores scs \
         JOIN rubric_criteria rc ON rc.id = scs.criterion_id \
         WHERE scs.submission_id = $1 ORDER BY rc.position",
    )
    .bind(submission_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(scores))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RubricScoreInput {
    pub criterion_id: Uuid,
    pub points: f64,
    pub comment: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RubricScoresBody {
    /// Exactly one entry per the rubric's own criteria.
    pub scores: Vec<RubricScoreInput>,
    /// The submission's overall summary comment, same field
    /// `PATCH .../grade` sets for a plain-graded assignment.
    pub feedback: Option<String>,
}

/// Grades a submission against its assignment's rubric: one score per
/// criterion, each `0..=that criterion's max_points`. The submission's own
/// `score` becomes their sum. This is the only way to grade a submission
/// once its assignment has a rubric — `PATCH .../grade` refuses.
#[utoipa::path(
    put,
    path = "/v1/submissions/{id}/rubric-scores",
    tag = "assessments",
    security(("bearer" = [])),
    request_body = RubricScoresBody,
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 200, description = "Graded", body = crate::coursework::Submission),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such submission", body = ProblemDetails),
        (status = 422, description = "This assignment has no rubric, an unknown/duplicate/missing criterion_id, or an out-of-range points value", body = ProblemDetails)
    )
)]
async fn put_rubric_scores(
    access: Access,
    Path(submission_id): Path<Uuid>,
    Json(body): Json<RubricScoresBody>,
) -> Result<Json<coursework::Submission>, ApiError> {
    let mut tx = access.db().begin().await?;
    let submission = coursework::fetch_submission(&mut tx, submission_id).await?;
    let assignment = coursework::fetch_assignment(&mut tx, submission.assignment_id).await?;
    let resource = section_resource(&mut tx, assignment.section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;
    let rubric = fetch_rubric(&mut tx, submission.assignment_id)
        .await?
        .ok_or_else(|| ApiError::Unprocessable("This assignment has no rubric".into()))?;

    let criteria_by_id: HashMap<Uuid, &RubricCriterion> =
        rubric.criteria.iter().map(|c| (c.id, c)).collect();
    if body.scores.len() != rubric.criteria.len() {
        return Err(ApiError::Unprocessable(
            "Every criterion needs exactly one score".into(),
        ));
    }
    let mut seen = HashSet::new();
    let mut total_points = 0.0;
    for score in &body.scores {
        let Some(criterion) = criteria_by_id.get(&score.criterion_id) else {
            return Err(ApiError::Unprocessable("Unknown criterion_id".into()));
        };
        if !seen.insert(score.criterion_id) {
            return Err(ApiError::Unprocessable(
                "Each criterion can only be scored once".into(),
            ));
        }
        if !(0.0..=criterion.max_points).contains(&score.points) || !score.points.is_finite() {
            return Err(ApiError::Unprocessable(format!(
                "{}'s score must be 0–{}",
                criterion.title, criterion.max_points
            )));
        }
        total_points += score.points;
    }

    sqlx::query("DELETE FROM submission_criterion_scores WHERE submission_id = $1")
        .bind(submission_id)
        .execute(&mut *tx)
        .await?;
    for score in &body.scores {
        let comment = score
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty());
        sqlx::query(
            "INSERT INTO submission_criterion_scores (submission_id, criterion_id, points, comment) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(submission_id)
        .bind(score.criterion_id)
        .bind(score.points)
        .bind(comment)
        .execute(&mut *tx)
        .await?;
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
    .bind(submission_id)
    .bind(total_points)
    .bind(feedback)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "submission.rubric_graded",
        "assignment_submission",
        &submission_id.to_string(),
        json!({ "score": total_points }),
    )
    .await?;
    let submission = coursework::fetch_submission(&mut tx, submission_id).await?;
    tx.commit().await?;
    Ok(Json(submission))
}
