//! Early-warning "at-risk" flags (PLAN.md §6): a
//! rule-based combination of low attendance, missed submissions and a
//! declining grade trend, computed live from the data those three
//! features (`attendance.rs`, `coursework.rs`, `grading.rs`) already
//! record — nothing new is stored, and nothing here is ML-based. A student is flagged "at risk" once at
//! least two of the three individual signals trigger, not just one: any
//! single signal alone is common and often meaningless on its own (a
//! single missed assignment, one absence with a doctor's note), but two
//! or more together is the actual early-warning worth a teacher's
//! attention.

use axum::Json;
use axum::extract::Path;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::keys;
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::courses::section_resource;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(at_risk_students))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

/// Below this attendance rate (present+late as a share of every recorded
/// session), with at least [`MIN_ATTENDANCE_RECORDS`] records to avoid
/// flagging on a tiny sample, triggers the attendance signal.
const LOW_ATTENDANCE_THRESHOLD: f64 = 0.75;
const MIN_ATTENDANCE_RECORDS: i64 = 5;

/// At least this many published, past-due assignments with no submission
/// at all (not just late) triggers the missed-submissions signal.
const MISSED_SUBMISSIONS_THRESHOLD: i64 = 2;

/// The most recent half of a student's graded submissions averaging at
/// least this many points below the earlier half (needs at least
/// [`MIN_GRADED_SUBMISSIONS`] to split into two meaningful halves)
/// triggers the declining-grade signal.
const DECLINING_GRADE_MARGIN: f64 = 10.0;
const MIN_GRADED_SUBMISSIONS: usize = 4;

#[derive(Debug, Serialize, ToSchema)]
pub struct AtRiskStudent {
    pub student_user_id: Uuid,
    pub student_id: String,
    pub display_name: String,
    /// `null` if there aren't enough attendance records yet to judge.
    pub attendance_rate: Option<f64>,
    pub attendance_flag: bool,
    pub missed_submissions: i64,
    pub submissions_flag: bool,
    /// Recent-half average minus earlier-half average, in points; `null`
    /// if there aren't enough graded submissions yet to judge. Negative
    /// means declining.
    pub grade_trend: Option<f64>,
    pub grade_flag: bool,
    /// How many of the three signals above triggered.
    pub flags_triggered: i32,
    /// `flags_triggered >= 2`.
    pub at_risk: bool,
}

async fn enrolled_students(
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<Vec<(Uuid, String, String)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT e.student_user_id, st.student_id, u.display_name \
         FROM enrollments e \
         JOIN students st ON st.user_id = e.student_user_id \
         JOIN users u ON u.id = st.user_id \
         WHERE e.section_id = $1 AND e.status = 'active' \
         ORDER BY st.student_id",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?)
}

async fn attendance_rates(
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<std::collections::HashMap<Uuid, (i64, i64)>, ApiError> {
    // (present_or_late, total) per student.
    let rows: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT student_user_id, \
         count(*) FILTER (WHERE status IN ('present', 'late'))::bigint AS present_or_late, \
         count(*)::bigint AS total \
         FROM attendance_records \
         WHERE section_id = $1 \
         GROUP BY student_user_id",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, present, total)| (id, (present, total)))
        .collect())
}

async fn missed_submission_counts(
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<std::collections::HashMap<Uuid, i64>, ApiError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT e.student_user_id, count(a.id)::bigint AS missed \
         FROM enrollments e \
         JOIN assignments a ON a.section_id = e.section_id \
             AND a.published AND a.due_at IS NOT NULL AND a.due_at < now() \
         LEFT JOIN assignment_submissions s \
             ON s.assignment_id = a.id AND s.student_user_id = e.student_user_id \
         WHERE e.section_id = $1 AND e.status = 'active' AND s.id IS NULL \
         GROUP BY e.student_user_id",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Recent-minus-earlier average score per student, splitting each
/// student's own graded submissions (ordered by submission time) into
/// two halves -- computed here rather than in SQL since the split point
/// depends on each student's own row count.
async fn grade_trends(
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<std::collections::HashMap<Uuid, f64>, ApiError> {
    let rows: Vec<(Uuid, f64)> = sqlx::query_as(
        "SELECT s.student_user_id, s.score::float8 \
         FROM assignment_submissions s \
         JOIN assignments a ON a.id = s.assignment_id \
         WHERE a.section_id = $1 AND s.score IS NOT NULL \
         ORDER BY s.student_user_id, s.submitted_at",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;

    let mut by_student: std::collections::HashMap<Uuid, Vec<f64>> =
        std::collections::HashMap::new();
    for (student_user_id, score) in rows {
        by_student.entry(student_user_id).or_default().push(score);
    }

    let mut trends = std::collections::HashMap::new();
    for (student_user_id, scores) in by_student {
        if scores.len() < MIN_GRADED_SUBMISSIONS {
            continue;
        }
        let mid = scores.len() / 2;
        let (earlier, recent) = scores.split_at(mid);
        let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
        trends.insert(student_user_id, avg(recent) - avg(earlier));
    }
    Ok(trends)
}

/// Every actively enrolled student in a section, each with their own
/// attendance/submission/grade-trend signals and whether they're
/// flagged at risk overall -- sorted with the most at-risk students
/// (by signals triggered, then lowest grade trend) first.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/at-risk-students",
    tag = "reports",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Every enrolled student with their at-risk signals", body = [AtRiskStudent]),
        (status = 403, description = "Missing grade.edit, attendance.mark or report.view for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn at_risk_students(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<AtRiskStudent>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let can_view = access.allows(keys::GRADE_EDIT, &resource)
        || access.allows(keys::ATTENDANCE_MARK, &resource)
        || access.allows(keys::REPORT_VIEW, &resource);
    if !can_view {
        return Err(forbidden());
    }

    let students = enrolled_students(&mut conn, section_id).await?;
    let attendance = attendance_rates(&mut conn, section_id).await?;
    let missed = missed_submission_counts(&mut conn, section_id).await?;
    let trends = grade_trends(&mut conn, section_id).await?;

    let mut results: Vec<AtRiskStudent> = students
        .into_iter()
        .map(|(student_user_id, student_id, display_name)| {
            let (attendance_rate, attendance_flag) = match attendance.get(&student_user_id) {
                Some(&(present, total)) if total >= MIN_ATTENDANCE_RECORDS => {
                    let rate = present as f64 / total as f64;
                    (Some(rate), rate < LOW_ATTENDANCE_THRESHOLD)
                }
                _ => (None, false),
            };
            let missed_submissions = missed.get(&student_user_id).copied().unwrap_or(0);
            let submissions_flag = missed_submissions >= MISSED_SUBMISSIONS_THRESHOLD;
            let grade_trend = trends.get(&student_user_id).copied();
            let grade_flag = grade_trend.is_some_and(|trend| trend <= -DECLINING_GRADE_MARGIN);
            let flags_triggered = [attendance_flag, submissions_flag, grade_flag]
                .into_iter()
                .filter(|&flag| flag)
                .count() as i32;
            AtRiskStudent {
                student_user_id,
                student_id,
                display_name,
                attendance_rate,
                attendance_flag,
                missed_submissions,
                submissions_flag,
                grade_trend,
                grade_flag,
                flags_triggered,
                at_risk: flags_triggered >= 2,
            }
        })
        .collect();

    results.sort_by(|a, b| {
        b.flags_triggered.cmp(&a.flags_triggered).then_with(|| {
            a.grade_trend
                .unwrap_or(f64::MAX)
                .partial_cmp(&b.grade_trend.unwrap_or(f64::MAX))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });

    Ok(Json(results))
}
