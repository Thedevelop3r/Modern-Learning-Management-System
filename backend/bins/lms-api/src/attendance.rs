//! Manual attendance per class session (PLAN.md §6; automatic
//! capture from live classes is a later addition), plus
//! guardian notifications on absence, and (see `guardian_student_attendance`)
//! the attendance slice of the guardian portal.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, Query, State};
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use mlms_rbac::keys;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::courses::section_resource;
use crate::students::{self, is_calendar_date};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_section_attendance, mark_attendance))
        .routes(routes!(list_student_attendance))
        .routes(routes!(my_attendance))
        .routes(routes!(guardian_student_attendance))
}

const STATUSES: &[&str] = &["present", "absent", "late", "excused"];

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AttendanceRecord {
    pub id: Uuid,
    pub section_id: Uuid,
    /// `YYYY-MM-DD`.
    pub session_date: String,
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    /// `present`, `absent`, `late` or `excused`.
    pub status: String,
    pub note: Option<String>,
    pub marked_at: String,
}

/// `SELECT` for [`AttendanceRecord`] followed by the given clause.
macro_rules! record_select {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.section_id, to_char(a.session_date, 'YYYY-MM-DD') AS session_date, \
             a.student_user_id, st.student_id, u.display_name, a.status, a.note, \
             to_json(a.marked_at) #>> '{}' AS marked_at \
             FROM attendance_records a \
             JOIN students st ON st.user_id = a.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AttendanceRecordWithSection {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub record: AttendanceRecord,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
}

/// `SELECT` for [`AttendanceRecordWithSection`] followed by the given clause.
macro_rules! record_with_section_select {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.section_id, to_char(a.session_date, 'YYYY-MM-DD') AS session_date, \
             a.student_user_id, st.student_id, u.display_name, a.status, a.note, \
             to_json(a.marked_at) #>> '{}' AS marked_at, \
             s.code AS section_code, c.code AS course_code, c.title AS course_title \
             FROM attendance_records a \
             JOIN students st ON st.user_id = a.student_user_id \
             JOIN users u ON u.id = st.user_id \
             JOIN sections s ON s.id = a.section_id \
             JOIN course_offerings o ON o.id = s.offering_id \
             JOIN courses c ON c.id = o.course_id ",
            $rest
        )
    };
}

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

#[derive(Debug, Deserialize, IntoParams)]
pub struct AttendanceQuery {
    /// `YYYY-MM-DD`.
    pub date: String,
}

/// A section's attendance for one session date, by student ID.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/attendance",
    tag = "attendance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id"), AttendanceQuery),
    responses(
        (status = 200, description = "Attendance records (empty where nothing was marked)", body = [AttendanceRecord]),
        (status = 403, description = "Missing org.structure.view or attendance.mark for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid date", body = ProblemDetails)
    )
)]
async fn list_section_attendance(
    access: Access,
    Path(section_id): Path<Uuid>,
    Query(query): Query<AttendanceQuery>,
) -> Result<Json<Vec<AttendanceRecord>>, ApiError> {
    let date = normalise_date(&query.date)?;
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    if !access.allows(keys::ORG_STRUCTURE_VIEW, &resource)
        && !access.allows(keys::ATTENDANCE_MARK, &resource)
    {
        return Err(forbidden());
    }
    let records = sqlx::query_as(record_select!(
        "WHERE a.section_id = $1 AND a.session_date = $2::date ORDER BY st.student_id"
    ))
    .bind(section_id)
    .bind(&date)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(records))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AttendanceEntry {
    pub student_user_id: Uuid,
    #[schema(example = "present")]
    pub status: String,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MarkAttendanceBody {
    #[schema(example = "2026-09-16")]
    pub session_date: String,
    pub records: Vec<AttendanceEntry>,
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

/// Marks attendance for a session date, replacing any records already
/// entered for the students given. At most 500 students per call.
#[utoipa::path(
    put,
    path = "/v1/sections/{id}/attendance",
    tag = "attendance",
    security(("bearer" = [])),
    request_body = MarkAttendanceBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Marked", body = [AttendanceRecord]),
        (status = 403, description = "Missing attendance.mark for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid date, status, note, too many rows, or a student not actively enrolled", body = ProblemDetails)
    )
)]
async fn mark_attendance(
    State(state): State<AppState>,
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<MarkAttendanceBody>,
) -> Result<Json<Vec<AttendanceRecord>>, ApiError> {
    let session_date = normalise_date(&body.session_date)?;
    if body.records.is_empty() || body.records.len() > 500 {
        return Err(ApiError::Unprocessable(
            "Mark 1–500 students at a time".into(),
        ));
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
        if !seen.insert(entry.student_user_id) {
            return Err(ApiError::Unprocessable(
                "The same student appears twice".into(),
            ));
        }
        entries.push((
            entry.student_user_id,
            entry.status.clone(),
            normalise_note(entry.note.as_deref())?,
        ));
    }

    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ATTENDANCE_MARK, &resource)?;

    let student_ids: Vec<Uuid> = entries.iter().map(|(id, _, _)| *id).collect();
    let enrolled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM enrollments \
         WHERE section_id = $1 AND status = 'active' AND student_user_id = ANY($2)",
    )
    .bind(section_id)
    .bind(&student_ids)
    .fetch_one(&mut *tx)
    .await?;
    if enrolled != student_ids.len() as i64 {
        return Err(ApiError::Unprocessable(
            "Every student must be actively enrolled in this section".into(),
        ));
    }

    for (student_user_id, status, note) in &entries {
        sqlx::query(
            "INSERT INTO attendance_records \
             (id, section_id, session_date, student_user_id, status, note, marked_by) \
             VALUES ($1, $2, $3::date, $4, $5, $6, $7) \
             ON CONFLICT (section_id, session_date, student_user_id) \
             DO UPDATE SET status = $5, note = $6, marked_by = $7, marked_at = now()",
        )
        .bind(new_id())
        .bind(section_id)
        .bind(&session_date)
        .bind(student_user_id)
        .bind(status)
        .bind(note)
        .bind(access.user_id())
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "attendance.marked",
        "section",
        &section_id.to_string(),
        json!({ "session_date": session_date, "students": student_ids.len() }),
    )
    .await?;
    let records = sqlx::query_as(record_select!(
        "WHERE a.section_id = $1 AND a.session_date = $2::date ORDER BY st.student_id"
    ))
    .bind(section_id)
    .bind(&session_date)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let absent: Vec<Uuid> = entries
        .iter()
        .filter(|(_, status, _)| status == "absent")
        .map(|(student_user_id, _, _)| *student_user_id)
        .collect();
    if !absent.is_empty() {
        let from = crate::mail_sender::sending_address(
            &state.control,
            access.user.tenant.record.context.tenant_id.as_uuid(),
        )
        .await;
        notify_guardians_of_absence(
            access.db(),
            &state.mailer,
            from.as_deref(),
            &state.pusher,
            section_id,
            &session_date,
            &absent,
        )
        .await;
    }

    Ok(Json(records))
}

/// Emails and in-app-notifies every guardian of every student in `absent`
/// (PLAN.md §6's own "guardian notifications on absence" bullet) —
/// best-effort, like every other notification this codebase sends, and run
/// after `mark_attendance`'s own transaction commits so a slow mail/push
/// send never holds a lock or risks the attendance write itself.
async fn notify_guardians_of_absence(
    tenant_db: &sqlx::PgPool,
    mailer: &mlms_mail::Mailer,
    from: Option<&str>,
    pusher: &mlms_push::Pusher,
    section_id: Uuid,
    session_date: &str,
    absent: &[Uuid],
) {
    let course_title: Option<String> = match sqlx::query_scalar(
        "SELECT c.title FROM sections s \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE s.id = $1",
    )
    .bind(section_id)
    .fetch_optional(tenant_db)
    .await
    {
        Ok(title) => title,
        Err(err) => {
            tracing::warn!(error = %err, "looking up the course for an absence notification failed");
            return;
        }
    };
    let course_title = course_title.as_deref().unwrap_or("class");

    #[derive(sqlx::FromRow)]
    struct Recipient {
        guardian_user_id: Uuid,
        guardian_email: Option<String>,
        student_name: String,
    }
    for &student_user_id in absent {
        let guardians: Vec<Recipient> = match sqlx::query_as(
            "SELECT sg.guardian_user_id, gu.email AS guardian_email, su.display_name AS student_name \
             FROM student_guardians sg \
             JOIN users gu ON gu.id = sg.guardian_user_id \
             JOIN users su ON su.id = sg.student_user_id \
             WHERE sg.student_user_id = $1",
        )
        .bind(student_user_id)
        .fetch_all(tenant_db)
        .await
        {
            Ok(rows) => rows,
            Err(err) => {
                tracing::warn!(error = %err, "looking up guardians for an absence notification failed");
                continue;
            }
        };
        for guardian in guardians {
            let title = format!("{} was marked absent", guardian.student_name);
            let body = format!(
                "{} was marked absent from {course_title} on {session_date}.",
                guardian.student_name
            );
            if let Some(email) = guardian.guardian_email
                && mlms_notify::email_enabled(
                    tenant_db,
                    guardian.guardian_user_id,
                    mlms_notify::kinds::ABSENCE_ALERT,
                )
                .await
            {
                let message = Email {
                    to: email.clone(),
                    subject: title.clone(),
                    text: body.clone(),
                };
                if let Err(err) = mailer.send_as(message, from).await {
                    tracing::warn!(error = %err, email, "sending an absence email failed");
                }
            }
            mlms_notify::notify(
                tenant_db,
                pusher,
                mlms_notify::Notification {
                    user_id: guardian.guardian_user_id,
                    kind: mlms_notify::kinds::ABSENCE_ALERT,
                    title: &title,
                    body: &body,
                },
            )
            .await;
        }
    }
}

/// A student's attendance history, most recent first (at most 200 rows).
#[utoipa::path(
    get,
    path = "/v1/students/{id}/attendance",
    tag = "attendance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student's user id")),
    responses(
        (status = 200, description = "Attendance records", body = [AttendanceRecordWithSection]),
        (status = 403, description = "Missing user.view or student.admit there", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn list_student_attendance(
    access: Access,
    Path(student_user_id): Path<Uuid>,
) -> Result<Json<Vec<AttendanceRecordWithSection>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = students::fetch_student(&mut conn, student_user_id).await?;
    if !students::can_view(&access, &students::student_resource(&student)) {
        return Err(forbidden());
    }
    let records = sqlx::query_as(record_with_section_select!(
        "WHERE a.student_user_id = $1 ORDER BY a.session_date DESC LIMIT 200"
    ))
    .bind(student_user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(records))
}

/// The signed-in student's own attendance (empty for other accounts).
#[utoipa::path(
    get,
    path = "/v1/me/attendance",
    tag = "attendance",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Attendance records", body = [AttendanceRecordWithSection])
    )
)]
async fn my_attendance(access: Access) -> Result<Json<Vec<AttendanceRecordWithSection>>, ApiError> {
    let records = sqlx::query_as(record_with_section_select!(
        "WHERE a.student_user_id = $1 ORDER BY a.session_date DESC LIMIT 200"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(records))
}

/// A linked student's attendance history, for their guardian (PLAN.md
/// §6's guardian portal) — the same shape as [`my_attendance`], gated by
/// [`students::guardian_can_view`] instead of the signed-in user being the
/// student themselves.
#[utoipa::path(
    get,
    path = "/v1/guardian/students/{id}/attendance",
    tag = "attendance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student's user id")),
    responses(
        (status = 200, description = "Attendance records", body = [AttendanceRecordWithSection]),
        (status = 403, description = "Not a guardian of this student", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn guardian_student_attendance(
    access: Access,
    Path(student_user_id): Path<Uuid>,
) -> Result<Json<Vec<AttendanceRecordWithSection>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    students::fetch_student(&mut conn, student_user_id).await?;
    if !students::guardian_can_view(&mut conn, access.user_id(), student_user_id).await? {
        return Err(forbidden());
    }
    let records = sqlx::query_as(record_with_section_select!(
        "WHERE a.student_user_id = $1 ORDER BY a.session_date DESC LIMIT 200"
    ))
    .bind(student_user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(records))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_checked() {
        assert_eq!(
            normalise_note(Some("  Late bus  ")).expect("valid"),
            Some("Late bus".to_owned())
        );
        assert_eq!(normalise_note(Some("  ")).expect("valid"), None);
        assert!(normalise_note(Some(&"x".repeat(501))).is_err());
    }

    #[test]
    fn dates_are_checked() {
        assert_eq!(normalise_date(" 2026-09-16 ").expect("valid"), "2026-09-16");
        assert!(normalise_date("16-09-2026").is_err());
    }
}
