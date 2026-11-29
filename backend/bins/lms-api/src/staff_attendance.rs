//! Staff attendance (PLAN.md §6 — QR-code
//! check-in, leave requests and guardian absence alerts are all shipped;
//! this closes the bullet entirely): a daily present/absent/late/excused
//! mark per staff member, mirroring `attendance.rs`'s own class-attendance
//! shape. Reviewed by whoever already holds `leave.manage` at that staff
//! member's own campus/department -- the same head-of-department/admin
//! audience leave requests already put there, reused rather than a new
//! permission invented for the same "who administers HR-ish things about
//! staff in my department" question.

use axum::Json;
use axum::extract::Query;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::staff::{fetch_member, member_resource};
use crate::students::is_calendar_date;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_staff_attendance, mark_staff_attendance))
        .routes(routes!(my_staff_attendance))
}

const STATUSES: &[&str] = &["present", "absent", "late", "excused"];

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn normalise_date(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if is_calendar_date(value) {
        Ok(value.to_owned())
    } else {
        Err(ApiError::Unprocessable("Dates use YYYY-MM-DD".into()))
    }
}

fn normalise_note(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(note) = value.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if note.chars().count() > 500 {
        return Err(ApiError::Unprocessable(
            "Notes must be at most 500 characters".into(),
        ));
    }
    Ok(Some(note.to_owned()))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct StaffAttendanceRecord {
    pub id: Uuid,
    pub staff_user_id: Uuid,
    #[schema(example = "GHS-SCI-2026-0042")]
    pub staff_id: String,
    pub display_name: String,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    /// `YYYY-MM-DD`.
    pub session_date: String,
    /// `present`, `absent`, `late` or `excused`.
    pub status: String,
    pub note: Option<String>,
    pub marked_at: String,
}

/// `SELECT` for [`StaffAttendanceRecord`] followed by the given clause.
macro_rules! record_select {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.staff_user_id, s.staff_id, u.display_name, \
             s.campus_id, s.department_id, \
             to_char(a.session_date, 'YYYY-MM-DD') AS session_date, \
             a.status, a.note, to_json(a.marked_at) #>> '{}' AS marked_at \
             FROM staff_attendance_records a \
             JOIN staff s ON s.user_id = a.staff_user_id \
             JOIN users u ON u.id = s.user_id ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct StaffAttendanceQuery {
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    /// `YYYY-MM-DD`.
    pub date: String,
}

/// Staff attendance for one date, across whichever campuses/departments
/// the caller holds `leave.manage` at -- the same "fetch broad, filter by
/// permission per row" shape `leave_requests.rs::list_leave_requests`
/// already established for the same reviewer audience.
#[utoipa::path(
    get,
    path = "/v1/staff-attendance",
    tag = "attendance",
    security(("bearer" = [])),
    params(StaffAttendanceQuery),
    responses(
        (status = 200, description = "Attendance records (empty where nothing was marked, or the caller has no leave.manage anywhere)", body = [StaffAttendanceRecord]),
        (status = 422, description = "Invalid date", body = ProblemDetails)
    )
)]
async fn list_staff_attendance(
    access: Access,
    Query(query): Query<StaffAttendanceQuery>,
) -> Result<Json<Vec<StaffAttendanceRecord>>, ApiError> {
    let date = normalise_date(&query.date)?;
    let rows: Vec<StaffAttendanceRecord> = sqlx::query_as(record_select!(
        "WHERE a.session_date = $1::date \
           AND ($2::uuid IS NULL OR s.campus_id = $2) \
           AND ($3::uuid IS NULL OR s.department_id = $3) \
         ORDER BY s.staff_id"
    ))
    .bind(&date)
    .bind(query.campus_id)
    .bind(query.department_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter(|row| {
                access.allows(
                    keys::LEAVE_MANAGE,
                    &Resource::unit(row.campus_id, row.department_id),
                )
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StaffAttendanceEntry {
    pub staff_user_id: Uuid,
    #[schema(example = "present")]
    pub status: String,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MarkStaffAttendanceBody {
    #[schema(example = "2026-09-16")]
    pub session_date: String,
    pub records: Vec<StaffAttendanceEntry>,
}

/// Marks attendance for a session date, replacing any records already
/// entered for the staff given. At most 500 staff per call. Every named
/// staff member must sit within a campus/department the caller holds
/// `leave.manage` at, checked one member at a time rather than trusting a
/// caller-supplied scope -- the same reasoning `mark_attendance`'s own
/// "every student must be actively enrolled" check applies to enrollment.
#[utoipa::path(
    put,
    path = "/v1/staff-attendance",
    tag = "attendance",
    security(("bearer" = [])),
    request_body = MarkStaffAttendanceBody,
    responses(
        (status = 200, description = "Marked", body = [StaffAttendanceRecord]),
        (status = 403, description = "Missing leave.manage for one of the named staff members", body = ProblemDetails),
        (status = 422, description = "Invalid date, status, note, too many rows, or a duplicate staff member", body = ProblemDetails)
    )
)]
async fn mark_staff_attendance(
    access: Access,
    Json(body): Json<MarkStaffAttendanceBody>,
) -> Result<Json<Vec<StaffAttendanceRecord>>, ApiError> {
    let session_date = normalise_date(&body.session_date)?;
    if body.records.is_empty() || body.records.len() > 500 {
        return Err(ApiError::Unprocessable("Mark 1–500 staff at a time".into()));
    }
    let mut seen = HashSet::with_capacity(body.records.len());
    let mut entries = Vec::with_capacity(body.records.len());
    for entry in &body.records {
        if !STATUSES.contains(&entry.status.as_str()) {
            return Err(ApiError::Unprocessable(format!(
                "status must be one of: {}",
                STATUSES.join(", ")
            )));
        }
        if !seen.insert(entry.staff_user_id) {
            return Err(ApiError::Unprocessable(
                "The same staff member appears twice".into(),
            ));
        }
        entries.push((
            entry.staff_user_id,
            entry.status.clone(),
            normalise_note(entry.note.as_deref())?,
        ));
    }

    let mut tx = access.db().begin().await?;
    for (staff_user_id, _, _) in &entries {
        let member = fetch_member(&mut tx, *staff_user_id).await?;
        if !access.allows(keys::LEAVE_MANAGE, &member_resource(&member)) {
            return Err(forbidden());
        }
    }

    for (staff_user_id, status, note) in &entries {
        sqlx::query(
            "INSERT INTO staff_attendance_records \
             (id, staff_user_id, session_date, status, note, marked_by) \
             VALUES ($1, $2, $3::date, $4, $5, $6) \
             ON CONFLICT (staff_user_id, session_date) \
             DO UPDATE SET status = $4, note = $5, marked_by = $6, marked_at = now()",
        )
        .bind(new_id())
        .bind(staff_user_id)
        .bind(&session_date)
        .bind(status)
        .bind(note)
        .bind(access.user_id())
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "staff_attendance.marked",
        "staff_attendance",
        &session_date,
        json!({ "session_date": session_date, "staff": entries.len() }),
    )
    .await?;

    let staff_ids: Vec<Uuid> = entries.iter().map(|(id, _, _)| *id).collect();
    let records = sqlx::query_as(record_select!(
        "WHERE a.session_date = $1::date AND a.staff_user_id = ANY($2) ORDER BY s.staff_id"
    ))
    .bind(&session_date)
    .bind(&staff_ids)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(records))
}

/// The signed-in staff member's own attendance history -- ownership is the
/// authorization, the same self-service reasoning `attendance.rs::my_attendance`
/// already established for a student's own class attendance.
#[utoipa::path(
    get,
    path = "/v1/me/staff-attendance",
    tag = "attendance",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The caller's own attendance records, most recent first", body = [StaffAttendanceRecord])
    )
)]
async fn my_staff_attendance(access: Access) -> Result<Json<Vec<StaffAttendanceRecord>>, ApiError> {
    let records = sqlx::query_as(record_select!(
        "WHERE a.staff_user_id = $1 ORDER BY a.session_date DESC LIMIT 200"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(records))
}
