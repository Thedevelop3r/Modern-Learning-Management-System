//! Admin/Principal dashboard summary (PLAN.md §6's own "Admin /
//! Principal" audience row: "Enrolment, admissions funnel, attendance
//! trends, ... fee collection status"). A single organisation-wide
//! aggregate, not scoped to one department or section -- the metrics a
//! principal actually opens this for. Every number is computed live from
//! data `students.rs`/`staff.rs`/`attendance.rs`/`finance.rs`/
//! `leave_requests.rs` already record; nothing new is stored here.
//!
//! `by_campus` (PLAN.md §6, "Multi-campus consolidated
//! reporting") is the same nine numbers again, grouped by `campus_id`
//! instead of collapsed organisation-wide -- `students`/`staff`/
//! `sections`/`leave_requests` all already carry a nullable `campus_id`
//! (a department, and anything under it, can be organisation-wide rather
//! than tied to one campus), so every campus-scoped table already has
//! what this needs; nothing new is stored here either.

use std::collections::HashMap;

use axum::Json;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(analytics_summary))
        .routes(routes!(analytics_by_campus))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AnalyticsSummary {
    pub active_students: i64,
    pub active_staff: i64,
    pub active_sections: i64,
    /// Active enrolments divided by active sections; `null` with no
    /// sections yet.
    pub avg_section_size: Option<f64>,
    /// Present-or-late share of every attendance record marked in the
    /// last 30 days, org-wide; `null` with nothing marked yet.
    pub attendance_rate_30d: Option<f64>,
    pub total_invoiced: f64,
    pub total_collected: f64,
    /// `total_collected / total_invoiced` (waived invoices excluded from
    /// both, the same "not actually owed" treatment `finance.rs` gives
    /// them elsewhere); `null` with nothing invoiced yet.
    pub fee_collection_rate: Option<f64>,
    pub pending_leave_requests: i64,
}

fn rate(numerator: f64, denominator: f64) -> Option<f64> {
    (denominator > 0.0).then(|| numerator / denominator)
}

/// A single organisation-wide snapshot for the admin/principal dashboard.
#[utoipa::path(
    get,
    path = "/v1/analytics/summary",
    tag = "reports",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Organisation-wide dashboard metrics", body = AnalyticsSummary),
        (status = 403, description = "Missing report.view at the organisation", body = ProblemDetails)
    )
)]
async fn analytics_summary(access: Access) -> Result<Json<AnalyticsSummary>, ApiError> {
    access.require(keys::REPORT_VIEW, &Resource::ORGANIZATION)?;
    let mut conn = access.db().acquire().await?;

    let active_students: i64 =
        sqlx::query_scalar("SELECT count(*) FROM students WHERE status = 'active'")
            .fetch_one(&mut *conn)
            .await?;
    let active_staff: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM staff s JOIN users u ON u.id = s.user_id WHERE u.status = 'active'",
    )
    .fetch_one(&mut *conn)
    .await?;
    let active_sections: i64 = sqlx::query_scalar("SELECT count(*) FROM sections")
        .fetch_one(&mut *conn)
        .await?;
    let active_enrollments: i64 =
        sqlx::query_scalar("SELECT count(*) FROM enrollments WHERE status = 'active'")
            .fetch_one(&mut *conn)
            .await?;
    let avg_section_size = rate(active_enrollments as f64, active_sections as f64);

    let (present_or_late, total_attendance): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status IN ('present', 'late')), count(*) \
         FROM attendance_records WHERE session_date >= (now()::date - interval '30 days')",
    )
    .fetch_one(&mut *conn)
    .await?;
    let attendance_rate_30d = rate(present_or_late as f64, total_attendance as f64);

    let (total_invoiced, total_collected): (f64, f64) = sqlx::query_as(
        "SELECT coalesce(sum(amount) FILTER (WHERE status IN ('pending', 'paid')), 0)::float8, \
         coalesce(sum(amount) FILTER (WHERE status = 'paid'), 0)::float8 \
         FROM invoices",
    )
    .fetch_one(&mut *conn)
    .await?;
    let fee_collection_rate = rate(total_collected, total_invoiced);

    let pending_leave_requests: i64 =
        sqlx::query_scalar("SELECT count(*) FROM leave_requests WHERE state = 'pending'")
            .fetch_one(&mut *conn)
            .await?;

    Ok(Json(AnalyticsSummary {
        active_students,
        active_staff,
        active_sections,
        avg_section_size,
        attendance_rate_30d,
        total_invoiced,
        total_collected,
        fee_collection_rate,
        pending_leave_requests,
    }))
}

#[derive(Debug, Default, Clone, Copy)]
struct CampusCounts {
    active_students: i64,
    active_staff: i64,
    active_sections: i64,
    active_enrollments: i64,
    present_or_late: i64,
    total_attendance: i64,
    total_invoiced: f64,
    total_collected: f64,
    pending_leave_requests: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CampusAnalytics {
    pub campus_id: Option<Uuid>,
    /// `null` for the row covering students/staff/sections not tied to
    /// any one campus, rather than a real campus's own name.
    pub campus_name: Option<String>,
    pub active_students: i64,
    pub active_staff: i64,
    pub active_sections: i64,
    pub avg_section_size: Option<f64>,
    pub attendance_rate_30d: Option<f64>,
    pub total_invoiced: f64,
    pub total_collected: f64,
    pub fee_collection_rate: Option<f64>,
    pub pending_leave_requests: i64,
}

/// The same nine numbers `analytics_summary` reports, grouped by campus
/// (PLAN.md §6's own "Multi-campus consolidated reporting" bullet). One
/// row per row in `campuses`, plus a final `campus_id: null` row covering
/// anything not tied to a specific campus -- a valid, already-established
/// state for a department (and everything under it) in this schema.
#[utoipa::path(
    get,
    path = "/v1/analytics/by-campus",
    tag = "reports",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Per-campus dashboard metrics, plus one row for anything not tied to a campus", body = [CampusAnalytics]),
        (status = 403, description = "Missing report.view at the organisation", body = ProblemDetails)
    )
)]
async fn analytics_by_campus(access: Access) -> Result<Json<Vec<CampusAnalytics>>, ApiError> {
    access.require(keys::REPORT_VIEW, &Resource::ORGANIZATION)?;
    let mut conn = access.db().acquire().await?;

    let mut counts: HashMap<Option<Uuid>, CampusCounts> = HashMap::new();

    let students: Vec<(Option<Uuid>, i64)> = sqlx::query_as(
        "SELECT campus_id, count(*) FROM students WHERE status = 'active' GROUP BY campus_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    for (campus_id, n) in students {
        counts.entry(campus_id).or_default().active_students = n;
    }

    let staff: Vec<(Option<Uuid>, i64)> = sqlx::query_as(
        "SELECT s.campus_id, count(*) FROM staff s JOIN users u ON u.id = s.user_id \
         WHERE u.status = 'active' GROUP BY s.campus_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    for (campus_id, n) in staff {
        counts.entry(campus_id).or_default().active_staff = n;
    }

    let sections: Vec<(Option<Uuid>, i64)> =
        sqlx::query_as("SELECT campus_id, count(*) FROM sections GROUP BY campus_id")
            .fetch_all(&mut *conn)
            .await?;
    for (campus_id, n) in sections {
        counts.entry(campus_id).or_default().active_sections = n;
    }

    let enrollments: Vec<(Option<Uuid>, i64)> = sqlx::query_as(
        "SELECT sec.campus_id, count(*) FROM enrollments e \
         JOIN sections sec ON sec.id = e.section_id \
         WHERE e.status = 'active' GROUP BY sec.campus_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    for (campus_id, n) in enrollments {
        counts.entry(campus_id).or_default().active_enrollments = n;
    }

    let attendance: Vec<(Option<Uuid>, i64, i64)> = sqlx::query_as(
        "SELECT sec.campus_id, count(*) FILTER (WHERE ar.status IN ('present', 'late')), count(*) \
         FROM attendance_records ar JOIN sections sec ON sec.id = ar.section_id \
         WHERE ar.session_date >= (now()::date - interval '30 days') \
         GROUP BY sec.campus_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    for (campus_id, present_or_late, total) in attendance {
        let entry = counts.entry(campus_id).or_default();
        entry.present_or_late = present_or_late;
        entry.total_attendance = total;
    }

    let invoices: Vec<(Option<Uuid>, f64, f64)> = sqlx::query_as(
        "SELECT st.campus_id, \
         coalesce(sum(i.amount) FILTER (WHERE i.status IN ('pending', 'paid')), 0)::float8, \
         coalesce(sum(i.amount) FILTER (WHERE i.status = 'paid'), 0)::float8 \
         FROM invoices i JOIN students st ON st.user_id = i.student_user_id \
         GROUP BY st.campus_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    for (campus_id, invoiced, collected) in invoices {
        let entry = counts.entry(campus_id).or_default();
        entry.total_invoiced = invoiced;
        entry.total_collected = collected;
    }

    let leave: Vec<(Option<Uuid>, i64)> = sqlx::query_as(
        "SELECT campus_id, count(*) FROM leave_requests WHERE state = 'pending' \
         GROUP BY campus_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    for (campus_id, n) in leave {
        counts.entry(campus_id).or_default().pending_leave_requests = n;
    }

    let campuses: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM campuses ORDER BY name")
            .fetch_all(&mut *conn)
            .await?;

    // Every real campus's own row, sorted by name via the `campuses`
    // query, then the organisation-wide (`campus_id: null`) row last.
    let result: Vec<CampusAnalytics> = campuses
        .into_iter()
        .map(|(id, name)| (Some(id), Some(name)))
        .chain(std::iter::once((None, None)))
        .map(|(campus_id, campus_name)| {
            let c = counts.get(&campus_id).copied().unwrap_or_default();
            CampusAnalytics {
                campus_id,
                campus_name,
                active_students: c.active_students,
                active_staff: c.active_staff,
                active_sections: c.active_sections,
                avg_section_size: rate(c.active_enrollments as f64, c.active_sections as f64),
                attendance_rate_30d: rate(c.present_or_late as f64, c.total_attendance as f64),
                total_invoiced: c.total_invoiced,
                total_collected: c.total_collected,
                fee_collection_rate: rate(c.total_collected, c.total_invoiced),
                pending_leave_requests: c.pending_leave_requests,
            }
        })
        .collect();

    Ok(Json(result))
}
