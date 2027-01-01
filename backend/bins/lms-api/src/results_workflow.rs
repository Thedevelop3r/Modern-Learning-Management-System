//! Result publication workflow: teacher -> head of department -> exam
//! office -> publish (PLAN.md §6). One `result_submissions`
//! row per section tracks the current stage; the final "publish" step
//! reuses `calculation::publish_section_results` — the exact same
//! compute-and-upsert logic the direct-publish endpoint already uses —
//! so results only ever get written to `course_results` one way.
//!
//! Not in this slice (separate PLAN.md §6 bullets): report cards,
//! transcripts (PDF, verifiable QR code), and grade change requests with
//! audit after publication. Once a section's results are published here,
//! reopening them is out of scope — that's what grade change requests are
//! for, not a resubmission of this same workflow.

use axum::Json;
use axum::extract::Path;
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
use crate::calculation::{PublishedResult, publish_section_results};
use crate::courses::section_resource;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(submission_status))
        .routes(routes!(submit_for_review))
        .routes(routes!(approve_submission))
        .routes(routes!(return_submission))
        .routes(routes!(publish_submission))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ResultSubmission {
    pub section_id: Uuid,
    /// `draft`, `submitted`, `hod_approved`, `published` or `returned`.
    pub state: String,
    pub submitted_by: Option<Uuid>,
    /// Display name of whoever submitted it, if any.
    pub submitted_by_name: Option<String>,
    pub submitted_at: Option<String>,
    pub reviewed_by: Option<Uuid>,
    /// Display name of whoever most recently reviewed it (approved or
    /// returned it), if any.
    pub reviewed_by_name: Option<String>,
    pub reviewed_at: Option<String>,
    /// Set by the reviewer that most recently returned it, if any.
    pub review_note: Option<String>,
    pub published_by: Option<Uuid>,
    /// Display name of whoever published it, if any.
    pub published_by_name: Option<String>,
    pub published_at: Option<String>,
}

/// Three separate `LEFT JOIN`s of the same `users` table, one per actor
/// column: a section can be submitted, reviewed and published by three
/// different people, and each of those columns is independently nullable
/// (a fresh `draft` row has none of them yet).
const SUBMISSION_SELECT: &str = "SELECT rs.section_id, rs.state, rs.submitted_by, \
     su.display_name AS submitted_by_name, \
     to_json(rs.submitted_at) #>> '{}' AS submitted_at, rs.reviewed_by, \
     ru.display_name AS reviewed_by_name, \
     to_json(rs.reviewed_at) #>> '{}' AS reviewed_at, rs.review_note, rs.published_by, \
     pu.display_name AS published_by_name, \
     to_json(rs.published_at) #>> '{}' AS published_at \
     FROM result_submissions rs \
     LEFT JOIN users su ON su.id = rs.submitted_by \
     LEFT JOIN users ru ON ru.id = rs.reviewed_by \
     LEFT JOIN users pu ON pu.id = rs.published_by \
     WHERE rs.section_id = $1";

/// Returns `409 Conflict` if results for `section_id` have already been
/// published; post-publication edits must go through grade change requests.
pub(crate) async fn ensure_results_not_published(
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<(), ApiError> {
    let state: Option<String> =
        sqlx::query_scalar("SELECT state FROM result_submissions WHERE section_id = $1")
            .bind(section_id)
            .fetch_optional(&mut *conn)
            .await?;
    if state.as_deref() == Some("published") {
        return Err(ApiError::Conflict(
            "Results for this section are already published; use grade change requests instead"
                .into(),
        ));
    }
    Ok(())
}

/// A section with no row yet is simply in the initial `draft` state.
async fn fetch_submission(
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<ResultSubmission, ApiError> {
    let existing: Option<ResultSubmission> = sqlx::query_as(SUBMISSION_SELECT)
        .bind(section_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(existing.unwrap_or(ResultSubmission {
        section_id,
        state: "draft".into(),
        submitted_by: None,
        submitted_by_name: None,
        submitted_at: None,
        reviewed_by: None,
        reviewed_by_name: None,
        reviewed_at: None,
        review_note: None,
        published_by: None,
        published_by_name: None,
        published_at: None,
    }))
}

#[utoipa::path(
    get,
    path = "/v1/sections/{id}/results/status",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "The section's current result-submission state", body = ResultSubmission),
        (status = 403, description = "Missing grade.edit, results.review or results.publish for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn submission_status(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<ResultSubmission>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let can_view = access.allows(keys::GRADE_EDIT, &resource)
        || access.allows(keys::RESULTS_REVIEW, &resource)
        || access.allows(keys::RESULTS_PUBLISH, &resource);
    if !can_view {
        return Err(forbidden());
    }
    Ok(Json(fetch_submission(&mut conn, section_id).await?))
}

/// The teacher (or anyone with `grade.edit` on the section) submits the
/// current gradebook for review. Works from `draft` (never submitted) or
/// `returned` (sent back for fixes); anything already in flight or
/// published is a conflict, not a silent overwrite.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/results/submit",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Submitted for review", body = ResultSubmission),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Already submitted, approved or published", body = ProblemDetails)
    )
)]
async fn submit_for_review(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<ResultSubmission>, ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;

    let id = new_id();
    let submitted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO result_submissions (id, section_id, state, submitted_by, submitted_at) \
         VALUES ($1, $2, 'submitted', $3, now()) \
         ON CONFLICT (section_id) DO UPDATE SET \
           state = 'submitted', submitted_by = EXCLUDED.submitted_by, \
           submitted_at = now(), updated_at = now() \
         WHERE result_submissions.state IN ('draft', 'returned') \
         RETURNING id",
    )
    .bind(id)
    .bind(section_id)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    if submitted.is_none() {
        return Err(ApiError::Conflict(
            "Results are already submitted, approved or published".into(),
        ));
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "section.results_submitted",
        "section",
        &section_id.to_string(),
        json!({}),
    )
    .await?;
    let submission = fetch_submission(&mut tx, section_id).await?;
    tx.commit().await?;
    Ok(Json(submission))
}

/// The head of department approves a submitted section, moving it to the
/// exam office's queue.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/results/approve",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Approved", body = ResultSubmission),
        (status = 403, description = "Missing results.review for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Results haven't been submitted for review", body = ProblemDetails)
    )
)]
async fn approve_submission(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<ResultSubmission>, ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::RESULTS_REVIEW, &resource)?;

    let approved: Option<Uuid> = sqlx::query_scalar(
        "UPDATE result_submissions SET state = 'hod_approved', reviewed_by = $2, \
         reviewed_at = now(), updated_at = now() \
         WHERE section_id = $1 AND state = 'submitted' RETURNING id",
    )
    .bind(section_id)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    if approved.is_none() {
        return Err(ApiError::Conflict(
            "Results must be submitted before they can be approved".into(),
        ));
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "section.results_approved",
        "section",
        &section_id.to_string(),
        json!({}),
    )
    .await?;
    let submission = fetch_submission(&mut tx, section_id).await?;
    tx.commit().await?;
    Ok(Json(submission))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReturnBody {
    /// Why it's being sent back, shown to whoever submitted or approved it.
    pub note: String,
}

fn normalise_note(note: &str) -> Result<String, ApiError> {
    let note = note.trim();
    if note.is_empty() || note.chars().count() > 1000 {
        return Err(ApiError::Unprocessable(
            "note must be 1-1000 characters".into(),
        ));
    }
    Ok(note.to_owned())
}

/// Sends a section's results back for fixes: the head of department can
/// return a `submitted` section, and the exam office can return one it's
/// already `hod_approved` (catching something the department missed).
/// Either way it goes back to the teacher, who resubmits through `submit`.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/results/return",
    tag = "grading",
    security(("bearer" = [])),
    request_body = ReturnBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Returned for fixes", body = ResultSubmission),
        (status = 403, description = "Missing results.review or results.publish for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Nothing awaiting review to return", body = ProblemDetails),
        (status = 422, description = "A note is required", body = ProblemDetails)
    )
)]
async fn return_submission(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<ReturnBody>,
) -> Result<Json<ResultSubmission>, ApiError> {
    let note = normalise_note(&body.note)?;
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;

    let current_state: Option<String> =
        sqlx::query_scalar("SELECT state FROM result_submissions WHERE section_id = $1 FOR UPDATE")
            .bind(section_id)
            .fetch_optional(&mut *tx)
            .await?;
    let required_permission = match current_state.as_deref() {
        Some("submitted") => keys::RESULTS_REVIEW,
        Some("hod_approved") => keys::RESULTS_PUBLISH,
        _ => {
            return Err(ApiError::Conflict(
                "Nothing is currently awaiting review for this section".into(),
            ));
        }
    };
    access.require(required_permission, &resource)?;

    sqlx::query(
        "UPDATE result_submissions SET state = 'returned', review_note = $2, \
         reviewed_by = $3, reviewed_at = now(), updated_at = now() WHERE section_id = $1",
    )
    .bind(section_id)
    .bind(&note)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "section.results_returned",
        "section",
        &section_id.to_string(),
        json!({ "note": note }),
    )
    .await?;
    let submission = fetch_submission(&mut tx, section_id).await?;
    tx.commit().await?;
    Ok(Json(submission))
}

/// The exam office gives final approval, which actually locks in the
/// results — the same `course_results` write the direct-publish endpoint
/// performs, just reached through the approval chain instead of
/// `grade.edit` alone.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/results/publish",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Published", body = [PublishedResult]),
        (status = 403, description = "Missing results.publish for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Results haven't been approved by the head of department", body = ProblemDetails)
    )
)]
async fn publish_submission(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<PublishedResult>>, ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::RESULTS_PUBLISH, &resource)?;

    let approved: Option<Uuid> = sqlx::query_scalar(
        "UPDATE result_submissions SET state = 'published', published_by = $2, \
         published_at = now(), updated_at = now() \
         WHERE section_id = $1 AND state = 'hod_approved' RETURNING id",
    )
    .bind(section_id)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    if approved.is_none() {
        return Err(ApiError::Conflict(
            "Results must be approved by the head of department before they can be published"
                .into(),
        ));
    }

    let published = publish_section_results(&mut tx, section_id, access.user_id()).await?;
    tx.commit().await?;
    Ok(Json(published))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_must_be_non_empty_and_not_absurdly_long() {
        assert!(normalise_note("Please recheck the final scores").is_ok());
        assert_eq!(normalise_note("  trimmed  ").expect("valid"), "trimmed");
        assert!(normalise_note("").is_err());
        assert!(normalise_note("   ").is_err());
        assert!(normalise_note(&"x".repeat(1001)).is_err());
        assert!(normalise_note(&"x".repeat(1000)).is_ok());
    }
}
