//! Role-aware "Today" dashboard summary (PLAN.md §4's "upcoming classes,
//! due assignments, unread announcements, quick actions" and "student, teacher and admin dashboards (basic analytics)").
//!
//! One endpoint, additive by what the caller actually has, rather than
//! three separate role-specific routes: a student sees their own upcoming
//! classes and 30-day attendance rate (from an active enrolment), teaching
//! staff see their taught sections' upcoming classes and ungraded
//! submissions (from holding `grade.edit` anywhere), and staff who can
//! manage academics see organisation-wide counts (from holding
//! `academics.manage` anywhere) — matching `mlms_rbac::holds_anywhere`'s own
//! stated purpose of deciding what a client shows. An account can see more
//! than one section if it holds more than one of these.

use axum::Json;
use mlms_http_common::ApiError;
use mlms_rbac::{holds_anywhere, keys};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::announcements;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<crate::AppState> {
    OpenApiRouter::new().routes(routes!(my_dashboard))
}

/// The next occurrence (today included) of one weekly timetable period.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct UpcomingClass {
    pub section_id: Uuid,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    /// `YYYY-MM-DD`.
    pub next_date: String,
    #[schema(example = "08:30")]
    pub starts_at: String,
    #[schema(example = "09:15")]
    pub ends_at: String,
    pub location: Option<String>,
}

/// A taught assignment with submissions still waiting to be graded.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PendingGrading {
    pub assignment_id: Uuid,
    pub title: String,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub pending: i64,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct OrganisationStats {
    pub active_students: i64,
    pub active_staff: i64,
    pub sections: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardSummary {
    pub unread_announcements: i64,
    /// Unread rows in the dedicated notifications feed (PLAN.md §6's
    /// "in-app" channel) — distinct from `unread_announcements`, since an
    /// announcement is broadcast to a scope while a notification (an
    /// assignment reminder, for now) is already personal.
    pub unread_notifications: i64,
    /// A student's (or, with none, teaching staff's) next few classes.
    pub upcoming_classes: Vec<UpcomingClass>,
    /// A student's attendance rate over the last 30 days, as a percentage;
    /// `null` without an active enrolment or with no records yet.
    pub attendance_rate_30d: Option<f64>,
    /// Assignments in taught sections with at least one ungraded
    /// submission; empty for a non-teaching account.
    pub pending_grading: Vec<PendingGrading>,
    /// Organisation-wide counts; `null` without `academics.manage`.
    pub organisation: Option<OrganisationStats>,
}

/// Finds the next occurrence (today included) of every weekly timetable
/// period for either the signed-in student's active enrolments, or (with
/// none) the sections they teach, closest first.
async fn upcoming_classes(
    access: &Access,
    is_student: bool,
) -> Result<Vec<UpcomingClass>, ApiError> {
    let sql = if is_student {
        "SELECT s.id AS section_id, s.code AS section_code, c.code AS course_code, c.title AS course_title, \
         to_char(current_date + (((tp.day_of_week - extract(dow from current_date)::int) + 7) % 7), 'YYYY-MM-DD') AS next_date, \
         to_char(tp.starts_at, 'HH24:MI') AS starts_at, to_char(tp.ends_at, 'HH24:MI') AS ends_at, tp.location \
         FROM timetable_periods tp \
         JOIN sections s ON s.id = tp.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN enrollments e ON e.section_id = s.id \
         WHERE e.student_user_id = $1 AND e.status = 'active' \
         ORDER BY next_date, tp.starts_at LIMIT 5"
    } else {
        "SELECT s.id AS section_id, s.code AS section_code, c.code AS course_code, c.title AS course_title, \
         to_char(current_date + (((tp.day_of_week - extract(dow from current_date)::int) + 7) % 7), 'YYYY-MM-DD') AS next_date, \
         to_char(tp.starts_at, 'HH24:MI') AS starts_at, to_char(tp.ends_at, 'HH24:MI') AS ends_at, tp.location \
         FROM timetable_periods tp \
         JOIN sections s ON s.id = tp.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN role_assignments ra ON ra.scope_type = 'section' AND ra.scope_id = s.id AND ra.user_id = $1 \
         ORDER BY next_date, tp.starts_at LIMIT 5"
    };
    Ok(sqlx::query_as(sql)
        .bind(access.user_id())
        .fetch_all(access.db())
        .await?)
}

/// A summary of upcoming classes, due assignments and organisation stats,
/// tailored to whatever the caller actually is or holds.
#[utoipa::path(
    get,
    path = "/v1/me/dashboard",
    tag = "dashboard",
    security(("bearer" = [])),
    responses((status = 200, description = "Dashboard summary", body = DashboardSummary))
)]
async fn my_dashboard(access: Access) -> Result<Json<DashboardSummary>, ApiError> {
    let db = access.db();
    let user_id = access.user_id();

    let unread_announcements = announcements::visible_announcements(&access)
        .await?
        .iter()
        .filter(|a| !a.read)
        .count() as i64;

    let is_student: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM enrollments WHERE student_user_id = $1 AND status = 'active')",
    )
    .bind(user_id)
    .fetch_one(db)
    .await?;

    let upcoming_classes = upcoming_classes(&access, is_student).await?;

    let attendance_rate_30d: Option<f64> = if is_student {
        sqlx::query_scalar(
            "SELECT round(100.0 * count(*) FILTER (WHERE status IN ('present', 'late')) \
             / NULLIF(count(*), 0), 1) \
             FROM attendance_records \
             WHERE student_user_id = $1 AND session_date >= current_date - interval '30 days'",
        )
        .bind(user_id)
        .fetch_one(db)
        .await?
    } else {
        None
    };

    let pending_grading = if holds_anywhere(&access.grants, keys::GRADE_EDIT) {
        sqlx::query_as(
            "SELECT a.id AS assignment_id, a.title, s.code AS section_code, c.code AS course_code, \
             count(sub.id) AS pending \
             FROM assignments a \
             JOIN assignment_submissions sub ON sub.assignment_id = a.id AND sub.score IS NULL \
             JOIN sections s ON s.id = a.section_id \
             JOIN course_offerings o ON o.id = s.offering_id \
             JOIN courses c ON c.id = o.course_id \
             JOIN role_assignments ra ON ra.scope_type = 'section' AND ra.scope_id = a.section_id \
                 AND ra.user_id = $1 \
             GROUP BY a.id, a.title, s.code, c.code \
             ORDER BY count(sub.id) DESC LIMIT 5",
        )
        .bind(user_id)
        .fetch_all(db)
        .await?
    } else {
        Vec::new()
    };

    let organisation = if holds_anywhere(&access.grants, keys::ACADEMICS_MANAGE) {
        Some(
            sqlx::query_as(
                "SELECT (SELECT count(*) FROM students WHERE status = 'active') AS active_students, \
                 (SELECT count(*) FROM staff st JOIN users u ON u.id = st.user_id WHERE u.status = 'active') \
                     AS active_staff, \
                 (SELECT count(*) FROM sections) AS sections",
            )
            .fetch_one(db)
            .await?,
        )
    } else {
        None
    };

    let unread_notifications: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND read_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(db)
    .await?;

    Ok(Json(DashboardSummary {
        unread_announcements,
        unread_notifications,
        upcoming_classes,
        attendance_rate_30d,
        pending_grading,
        organisation,
    }))
}
