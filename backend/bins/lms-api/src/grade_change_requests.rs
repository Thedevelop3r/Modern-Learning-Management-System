//! Grade change requests with audit (PLAN.md §6, the last
//! piece): the one sanctioned way to correct a single student's already-
//! *published* result. `course_results` rows are otherwise locked once
//! published (`calculation.rs`/`results_workflow.rs`) — this is a
//! request-then-review flow, not a direct edit, so every correction has a
//! stated reason and a reviewer, with the before/after values snapshotted
//! onto the request itself (the audit log alone isn't queryable per-result).
//!
//! Deliberately a single review step, not the full teacher → HOD → exam
//! office chain `results_workflow.rs` uses for the original publication:
//! either the head of department or the exam office (`results.review` or
//! `results.publish`) can approve or reject one correction, matching how
//! this is actually used in practice — a one-off fix, not a fresh batch
//! publication.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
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
use crate::calculation::{evaluate_formula, resolve_formula};
use crate::courses::section_resource;
use crate::grading::{resolve_band, resolve_bands_for};
use mlms_core::new_id;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_requests, create_request))
        .routes(routes!(approve_request))
        .routes(routes!(reject_request))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct GradeChangeRequest {
    pub id: Uuid,
    pub course_result_id: Uuid,
    pub requested_by: Uuid,
    pub requested_at: String,
    pub reason: String,
    pub requested_percent: f64,
    /// `pending`, `applied` or `rejected`.
    pub state: String,
    pub reviewed_by: Option<Uuid>,
    pub reviewed_at: Option<String>,
    pub review_note: Option<String>,
    pub previous_percent: f64,
    pub previous_band_label: Option<String>,
    pub previous_grade_points: f64,
}

/// `SELECT` for [`GradeChangeRequest`] followed by the given clause.
macro_rules! request_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, course_result_id, requested_by, \
             to_json(requested_at) #>> '{}' AS requested_at, reason, \
             requested_percent::float8 AS requested_percent, state, reviewed_by, \
             to_json(reviewed_at) #>> '{}' AS reviewed_at, review_note, \
             previous_percent::float8 AS previous_percent, previous_band_label, \
             previous_grade_points::float8 AS previous_grade_points \
             FROM grade_change_requests ",
            $rest
        )
    };
}

/// The `course_results` row a request targets, plus what's needed to
/// resolve a corrected band and grade points for it.
#[derive(sqlx::FromRow)]
struct CourseResultContext {
    section_id: Uuid,
    credit_hours: f64,
    percent: f64,
    band_label: Option<String>,
    grade_points: f64,
    department_id: Option<Uuid>,
    program_id: Option<Uuid>,
    term_id: Uuid,
}

async fn fetch_course_result(
    conn: &mut PgConnection,
    course_result_id: Uuid,
) -> Result<CourseResultContext, ApiError> {
    sqlx::query_as(
        "SELECT cr.section_id, cr.credit_hours::float8 AS credit_hours, \
         cr.percent::float8 AS percent, cr.band_label, \
         cr.grade_points::float8 AS grade_points, c.department_id, st.program_id, \
         cr.term_id \
         FROM course_results cr \
         JOIN courses c ON c.id = cr.course_id \
         JOIN students st ON st.user_id = cr.student_user_id \
         WHERE cr.id = $1",
    )
    .bind(course_result_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such published result".into()))
}

fn normalise_reason(reason: &str) -> Result<String, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 1000 {
        return Err(ApiError::Unprocessable(
            "reason must be 1-1000 characters".into(),
        ));
    }
    Ok(reason.to_owned())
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

fn normalise_percent(percent: f64) -> Result<f64, ApiError> {
    if percent.is_finite() && (0.0..=100.0).contains(&percent) {
        Ok(percent)
    } else {
        Err(ApiError::Unprocessable(
            "requested_percent must be 0-100".into(),
        ))
    }
}

#[utoipa::path(
    get,
    path = "/v1/course-results/{id}/grade-change-requests",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Course result id")),
    responses(
        (status = 200, description = "Requests for this result, newest first", body = [GradeChangeRequest]),
        (status = 403, description = "Missing grade.edit, results.review or results.publish for the section", body = ProblemDetails),
        (status = 404, description = "No such published result", body = ProblemDetails)
    )
)]
async fn list_requests(
    access: Access,
    Path(course_result_id): Path<Uuid>,
) -> Result<Json<Vec<GradeChangeRequest>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let result = fetch_course_result(&mut conn, course_result_id).await?;
    let resource = section_resource(&mut conn, result.section_id).await?;
    let can_view = access.allows(keys::GRADE_EDIT, &resource)
        || access.allows(keys::RESULTS_REVIEW, &resource)
        || access.allows(keys::RESULTS_PUBLISH, &resource);
    if !can_view {
        return Err(forbidden());
    }
    let requests = sqlx::query_as(request_select!(
        "WHERE course_result_id = $1 ORDER BY requested_at DESC"
    ))
    .bind(course_result_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(requests))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateGradeChangeRequestBody {
    #[schema(example = "Marking error on the final exam")]
    pub reason: String,
    pub requested_percent: f64,
}

#[utoipa::path(
    post,
    path = "/v1/course-results/{id}/grade-change-requests",
    tag = "grading",
    security(("bearer" = [])),
    request_body = CreateGradeChangeRequestBody,
    params(("id" = Uuid, Path, description = "Course result id")),
    responses(
        (status = 201, description = "Requested", body = GradeChangeRequest),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such published result", body = ProblemDetails),
        (status = 409, description = "A request is already pending for this result", body = ProblemDetails),
        (status = 422, description = "Invalid reason or percent", body = ProblemDetails)
    )
)]
async fn create_request(
    access: Access,
    Path(course_result_id): Path<Uuid>,
    Json(body): Json<CreateGradeChangeRequestBody>,
) -> Result<(StatusCode, Json<GradeChangeRequest>), ApiError> {
    let reason = normalise_reason(&body.reason)?;
    let requested_percent = normalise_percent(body.requested_percent)?;

    let mut tx = access.db().begin().await?;
    let result = fetch_course_result(&mut tx, course_result_id).await?;
    let resource = section_resource(&mut tx, result.section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;

    let id = new_id();
    sqlx::query(
        "INSERT INTO grade_change_requests \
         (id, course_result_id, requested_by, reason, requested_percent, \
          previous_percent, previous_band_label, previous_grade_points) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(course_result_id)
    .bind(access.user_id())
    .bind(&reason)
    .bind(requested_percent)
    .bind(result.percent)
    .bind(&result.band_label)
    .bind(result.grade_points)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A request is already pending for this result".into())
        }
        _ => ApiError::from(err),
    })?;

    audit::record(
        &mut tx,
        access.user_id(),
        "grade_change_request.created",
        "course_result",
        &course_result_id.to_string(),
        json!({ "reason": reason, "requested_percent": requested_percent }),
    )
    .await?;

    let request: GradeChangeRequest = sqlx::query_as(request_select!("WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(request)))
}

/// Fetches the pending request's target section, for the permission check,
/// without yet claiming it.
async fn fetch_request_section(
    conn: &mut PgConnection,
    request_id: Uuid,
) -> Result<Uuid, ApiError> {
    let course_result_id: Uuid =
        sqlx::query_scalar("SELECT course_result_id FROM grade_change_requests WHERE id = $1")
            .bind(request_id)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| ApiError::NotFound("No such grade change request".into()))?;
    Ok(fetch_course_result(conn, course_result_id)
        .await?
        .section_id)
}

#[utoipa::path(
    post,
    path = "/v1/grade-change-requests/{id}/approve",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Grade change request id")),
    responses(
        (status = 200, description = "Approved and applied", body = GradeChangeRequest),
        (status = 403, description = "Missing results.review or results.publish for the section", body = ProblemDetails),
        (status = 404, description = "No such grade change request", body = ProblemDetails),
        (status = 409, description = "Already reviewed", body = ProblemDetails)
    )
)]
async fn approve_request(
    access: Access,
    Path(request_id): Path<Uuid>,
) -> Result<Json<GradeChangeRequest>, ApiError> {
    let mut tx = access.db().begin().await?;
    let section_id = fetch_request_section(&mut tx, request_id).await?;
    let resource = section_resource(&mut tx, section_id).await?;
    if !access.allows(keys::RESULTS_REVIEW, &resource)
        && !access.allows(keys::RESULTS_PUBLISH, &resource)
    {
        return Err(forbidden());
    }

    let claimed: Option<(Uuid, f64)> = sqlx::query_as(
        "UPDATE grade_change_requests SET state = 'applied', reviewed_by = $2, \
         reviewed_at = now() WHERE id = $1 AND state = 'pending' \
         RETURNING course_result_id, requested_percent::float8",
    )
    .bind(request_id)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((course_result_id, requested_percent)) = claimed else {
        return Err(ApiError::Conflict(
            "This request has already been reviewed".into(),
        ));
    };

    let result = fetch_course_result(&mut tx, course_result_id).await?;
    let bands = resolve_bands_for(
        &mut tx,
        result.department_id,
        result.program_id,
        Some(result.term_id),
    )
    .await?;
    let band = resolve_band(&bands, requested_percent);
    let band_grade_points = band.as_ref().and_then(|band| band.grade_points);
    let band_label = band.as_ref().map(|band| band.label.clone());

    let formula = resolve_formula(&mut tx, result.department_id, result.program_id).await?;
    let grade_points = match &formula {
        Some(formula) => evaluate_formula(
            &formula.formula,
            requested_percent,
            band_grade_points.unwrap_or(0.0),
            result.credit_hours,
            formula.grace_marks,
        )?,
        None => band_grade_points.unwrap_or(0.0),
    };

    sqlx::query(
        "UPDATE course_results SET percent = $2, band_label = $3, \
         band_grade_points = $4, grade_points = $5, \
         calculation_formula_id = $6 WHERE id = $1",
    )
    .bind(course_result_id)
    .bind(requested_percent)
    .bind(&band_label)
    .bind(band_grade_points)
    .bind(grade_points)
    .bind(formula.as_ref().map(|formula| formula.id))
    .execute(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "grade_change_request.applied",
        "course_result",
        &course_result_id.to_string(),
        json!({
            "request_id": request_id,
            "previous_percent": result.percent,
            "new_percent": requested_percent,
            "new_grade_points": grade_points,
        }),
    )
    .await?;

    let request = sqlx::query_as(request_select!("WHERE id = $1"))
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(request))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RejectGradeChangeRequestBody {
    pub note: String,
}

#[utoipa::path(
    post,
    path = "/v1/grade-change-requests/{id}/reject",
    tag = "grading",
    security(("bearer" = [])),
    request_body = RejectGradeChangeRequestBody,
    params(("id" = Uuid, Path, description = "Grade change request id")),
    responses(
        (status = 200, description = "Rejected", body = GradeChangeRequest),
        (status = 403, description = "Missing results.review or results.publish for the section", body = ProblemDetails),
        (status = 404, description = "No such grade change request", body = ProblemDetails),
        (status = 409, description = "Already reviewed", body = ProblemDetails),
        (status = 422, description = "A note is required", body = ProblemDetails)
    )
)]
async fn reject_request(
    access: Access,
    Path(request_id): Path<Uuid>,
    Json(body): Json<RejectGradeChangeRequestBody>,
) -> Result<Json<GradeChangeRequest>, ApiError> {
    let note = normalise_note(&body.note)?;
    let mut tx = access.db().begin().await?;
    let section_id = fetch_request_section(&mut tx, request_id).await?;
    let resource = section_resource(&mut tx, section_id).await?;
    if !access.allows(keys::RESULTS_REVIEW, &resource)
        && !access.allows(keys::RESULTS_PUBLISH, &resource)
    {
        return Err(forbidden());
    }

    let claimed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE grade_change_requests SET state = 'rejected', reviewed_by = $2, \
         reviewed_at = now(), review_note = $3 WHERE id = $1 AND state = 'pending' \
         RETURNING id",
    )
    .bind(request_id)
    .bind(access.user_id())
    .bind(&note)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        return Err(ApiError::Conflict(
            "This request has already been reviewed".into(),
        ));
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "grade_change_request.rejected",
        "grade_change_request",
        &request_id.to_string(),
        json!({ "note": note }),
    )
    .await?;

    let request = sqlx::query_as(request_select!("WHERE id = $1"))
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(request))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_notes_and_percents_are_validated() {
        assert!(normalise_reason("Marking error").is_ok());
        assert!(normalise_reason("").is_err());
        assert!(normalise_reason("   ").is_err());
        assert!(normalise_reason(&"x".repeat(1001)).is_err());

        assert!(normalise_note("Looks correct to me").is_ok());
        assert!(normalise_note("").is_err());

        assert!(normalise_percent(0.0).is_ok());
        assert!(normalise_percent(100.0).is_ok());
        assert!(normalise_percent(79.5).is_ok());
        assert!(normalise_percent(-0.1).is_err());
        assert!(normalise_percent(100.1).is_err());
        assert!(normalise_percent(f64::NAN).is_err());
    }
}
