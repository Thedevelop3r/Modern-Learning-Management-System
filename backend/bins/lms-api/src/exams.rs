//! Exam scheduling, seating, accommodations and moderation (PLAN.md
//! §6 -- "scheduling, seating/rooms, ... moderation,
//! accommodations (extra time, breaks)"; essay & file-upload questions
//! and webcam proctoring are the rest of that same bullet and are not
//! attempted here). An exam sits on a section, at a date/time/room; a
//! seat number is assigned per actively-enrolled student once the
//! roster is known. Accommodations (extra time/break minutes) are
//! informational -- there's no live exam-taking timer here to extend,
//! only a schedule -- so they surface as the student's own adjusted
//! end time. Moderation notes are an append-only invigilator log, like
//! `audit_log`.

use std::collections::HashSet;

use axum::Json;
use axum::extract::Path;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::keys;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::courses::section_resource;
use crate::students::is_calendar_date;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_exams, create_exam))
        .routes(routes!(list_seating, assign_seating))
        .routes(routes!(list_accommodations))
        .routes(routes!(set_accommodation))
        .routes(routes!(list_moderation_notes, add_moderation_note))
        .routes(routes!(my_exams))
        .routes(routes!(my_exam_history))
        .routes(routes!(my_exam_admit_card))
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

/// `HH:MM`, hours 00–23 and minutes 00–59.
fn normalise_time(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    let bytes = value.as_bytes();
    let valid = bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0..2].iter().all(u8::is_ascii_digit)
        && bytes[3..5].iter().all(u8::is_ascii_digit)
        && value[0..2].parse::<u32>().is_ok_and(|h| h < 24)
        && value[3..5].parse::<u32>().is_ok_and(|m| m < 60);
    if valid {
        Ok(value.to_owned())
    } else {
        Err(ApiError::Unprocessable("Times use 24-hour HH:MM".into()))
    }
}

fn normalise_title(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ApiError::Unprocessable("Enter a title".into()));
    }
    if value.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be at most 200 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

fn normalise_room(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(room) = value.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    if room.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "Rooms must be at most 100 characters".into(),
        ));
    }
    Ok(Some(room.to_owned()))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Exam {
    pub id: Uuid,
    pub section_id: Uuid,
    pub title: String,
    /// `YYYY-MM-DD`.
    pub exam_date: String,
    /// `HH:MM`.
    pub starts_at: String,
    /// `HH:MM`.
    pub ends_at: String,
    pub room: Option<String>,
}

/// `SELECT` for [`Exam`] followed by the given clause.
macro_rules! exam_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, section_id, title, to_char(exam_date, 'YYYY-MM-DD') AS exam_date, \
             to_char(starts_at, 'HH24:MI') AS starts_at, to_char(ends_at, 'HH24:MI') AS ends_at, \
             room FROM exams ",
            $rest
        )
    };
}

/// A section's own scheduled exams, soonest first.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/exams",
    tag = "exams",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Exams", body = [Exam]),
        (status = 403, description = "Missing org.structure.view or assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_exams(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<Exam>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    if !access.allows(keys::ORG_STRUCTURE_VIEW, &resource)
        && !access.allows(keys::ASSESSMENT_MANAGE, &resource)
    {
        return Err(forbidden());
    }
    let exams = sqlx::query_as(exam_select!(
        "WHERE section_id = $1 ORDER BY exam_date, starts_at"
    ))
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(exams))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateExamBody {
    pub title: String,
    #[schema(example = "2026-12-10")]
    pub exam_date: String,
    #[schema(example = "09:00")]
    pub starts_at: String,
    #[schema(example = "11:00")]
    pub ends_at: String,
    pub room: Option<String>,
}

/// Schedules an exam for a section.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/exams",
    tag = "exams",
    security(("bearer" = [])),
    request_body = CreateExamBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Created", body = Exam),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid title, date, times or room", body = ProblemDetails)
    )
)]
async fn create_exam(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<CreateExamBody>,
) -> Result<(axum::http::StatusCode, Json<Exam>), ApiError> {
    let title = normalise_title(&body.title)?;
    let exam_date = normalise_date(&body.exam_date)?;
    let starts_at = normalise_time(&body.starts_at)?;
    let ends_at = normalise_time(&body.ends_at)?;
    if ends_at <= starts_at {
        return Err(ApiError::Unprocessable(
            "ends_at must be after starts_at".into(),
        ));
    }
    let room = normalise_room(body.room.as_deref())?;

    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;

    let id = new_id();
    sqlx::query(
        "INSERT INTO exams (id, section_id, title, exam_date, starts_at, ends_at, room, created_by) \
         VALUES ($1, $2, $3, $4::date, $5::time, $6::time, $7, $8)",
    )
    .bind(id)
    .bind(section_id)
    .bind(&title)
    .bind(&exam_date)
    .bind(&starts_at)
    .bind(&ends_at)
    .bind(&room)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    let exam: Exam = sqlx::query_as(exam_select!("WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((axum::http::StatusCode::CREATED, Json(exam)))
}

/// An exam's own section id and resource, or 404.
async fn exam_section(conn: &mut sqlx::PgConnection, exam_id: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT section_id FROM exams WHERE id = $1")
        .bind(exam_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such exam".into()))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ExamSeat {
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    pub seat_number: String,
}

/// `SELECT` for [`ExamSeat`] followed by the given clause.
macro_rules! seat_select {
    ($rest:literal) => {
        concat!(
            "SELECT es.student_user_id, st.student_id, u.display_name, es.seat_number \
             FROM exam_seats es \
             JOIN students st ON st.user_id = es.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

/// An exam's seating chart, by seat number.
#[utoipa::path(
    get,
    path = "/v1/exams/{id}/seating",
    tag = "exams",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Exam id")),
    responses(
        (status = 200, description = "Seat assignments (empty where nothing was assigned)", body = [ExamSeat]),
        (status = 403, description = "Missing org.structure.view or assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such exam", body = ProblemDetails)
    )
)]
async fn list_seating(
    access: Access,
    Path(exam_id): Path<Uuid>,
) -> Result<Json<Vec<ExamSeat>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let section_id = exam_section(&mut conn, exam_id).await?;
    let resource = section_resource(&mut conn, section_id).await?;
    if !access.allows(keys::ORG_STRUCTURE_VIEW, &resource)
        && !access.allows(keys::ASSESSMENT_MANAGE, &resource)
    {
        return Err(forbidden());
    }
    let seats = sqlx::query_as(seat_select!(
        "WHERE es.exam_id = $1 ORDER BY es.seat_number"
    ))
    .bind(exam_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(seats))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SeatAssignment {
    pub student_user_id: Uuid,
    #[schema(example = "A12")]
    pub seat_number: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AssignSeatingBody {
    pub assignments: Vec<SeatAssignment>,
}

fn normalise_seat_number(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ApiError::Unprocessable("Enter a seat number".into()));
    }
    if value.chars().count() > 20 {
        return Err(ApiError::Unprocessable(
            "Seat numbers must be at most 20 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

/// Replaces an exam's whole seating chart. At most 500 seats per call.
#[utoipa::path(
    put,
    path = "/v1/exams/{id}/seating",
    tag = "exams",
    security(("bearer" = [])),
    request_body = AssignSeatingBody,
    params(("id" = Uuid, Path, description = "Exam id")),
    responses(
        (status = 200, description = "Assigned", body = [ExamSeat]),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such exam", body = ProblemDetails),
        (status = 422, description = "Too many rows, a duplicate seat or student, or a student not actively enrolled", body = ProblemDetails)
    )
)]
async fn assign_seating(
    access: Access,
    Path(exam_id): Path<Uuid>,
    Json(body): Json<AssignSeatingBody>,
) -> Result<Json<Vec<ExamSeat>>, ApiError> {
    if body.assignments.len() > 500 {
        return Err(ApiError::Unprocessable(
            "Assign at most 500 seats at a time".into(),
        ));
    }
    let mut seen_students = HashSet::with_capacity(body.assignments.len());
    let mut seen_seats = HashSet::with_capacity(body.assignments.len());
    let mut entries = Vec::with_capacity(body.assignments.len());
    for assignment in &body.assignments {
        let seat_number = normalise_seat_number(&assignment.seat_number)?;
        if !seen_students.insert(assignment.student_user_id) {
            return Err(ApiError::Unprocessable(
                "The same student appears twice".into(),
            ));
        }
        if !seen_seats.insert(seat_number.clone()) {
            return Err(ApiError::Unprocessable(
                "The same seat number appears twice".into(),
            ));
        }
        entries.push((assignment.student_user_id, seat_number));
    }

    let mut tx = access.db().begin().await?;
    let section_id = exam_section(&mut tx, exam_id).await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;

    let student_ids: Vec<Uuid> = entries.iter().map(|(id, _)| *id).collect();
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

    sqlx::query("DELETE FROM exam_seats WHERE exam_id = $1")
        .bind(exam_id)
        .execute(&mut *tx)
        .await?;
    for (student_user_id, seat_number) in &entries {
        sqlx::query(
            "INSERT INTO exam_seats (exam_id, student_user_id, seat_number) VALUES ($1, $2, $3)",
        )
        .bind(exam_id)
        .bind(student_user_id)
        .bind(seat_number)
        .execute(&mut *tx)
        .await?;
    }
    let seats = sqlx::query_as(seat_select!(
        "WHERE es.exam_id = $1 ORDER BY es.seat_number"
    ))
    .bind(exam_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(seats))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ExamAccommodation {
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    pub extra_minutes: i32,
    pub break_minutes: i32,
    pub notes: Option<String>,
}

/// `SELECT` for [`ExamAccommodation`] followed by the given clause.
macro_rules! accommodation_select {
    ($rest:literal) => {
        concat!(
            "SELECT ea.student_user_id, st.student_id, u.display_name, \
             ea.extra_minutes, ea.break_minutes, ea.notes \
             FROM exam_accommodations ea \
             JOIN students st ON st.user_id = ea.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

/// An exam's accommodations (extra time/break minutes), by student.
#[utoipa::path(
    get,
    path = "/v1/exams/{id}/accommodations",
    tag = "exams",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Exam id")),
    responses(
        (status = 200, description = "Accommodations (empty where none are set)", body = [ExamAccommodation]),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such exam", body = ProblemDetails)
    )
)]
async fn list_accommodations(
    access: Access,
    Path(exam_id): Path<Uuid>,
) -> Result<Json<Vec<ExamAccommodation>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let section_id = exam_section(&mut conn, exam_id).await?;
    let resource = section_resource(&mut conn, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;
    let accommodations = sqlx::query_as(accommodation_select!(
        "WHERE ea.exam_id = $1 ORDER BY u.display_name"
    ))
    .bind(exam_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(accommodations))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetAccommodationBody {
    #[serde(default)]
    pub extra_minutes: i32,
    #[serde(default)]
    pub break_minutes: i32,
    pub notes: Option<String>,
}

fn normalise_minutes(value: i32, field: &str) -> Result<i32, ApiError> {
    if !(0..=480).contains(&value) {
        return Err(ApiError::Unprocessable(format!(
            "{field} must be 0\u{2013}480 minutes"
        )));
    }
    Ok(value)
}

fn normalise_notes(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(notes) = value.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if notes.chars().count() > 2000 {
        return Err(ApiError::Unprocessable(
            "Notes must be at most 2000 characters".into(),
        ));
    }
    Ok(Some(notes.to_owned()))
}

/// Sets (or, with zero minutes and no notes, effectively clears) one
/// student's accommodation for an exam. The student must be actively
/// enrolled in the exam's section.
#[utoipa::path(
    put,
    path = "/v1/exams/{id}/accommodations/{student_id}",
    tag = "exams",
    security(("bearer" = [])),
    request_body = SetAccommodationBody,
    params(
        ("id" = Uuid, Path, description = "Exam id"),
        ("student_id" = Uuid, Path, description = "Student's user id")
    ),
    responses(
        (status = 200, description = "Set", body = ExamAccommodation),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such exam", body = ProblemDetails),
        (status = 422, description = "Invalid minutes/notes, or the student isn't actively enrolled", body = ProblemDetails)
    )
)]
async fn set_accommodation(
    access: Access,
    Path((exam_id, student_user_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<SetAccommodationBody>,
) -> Result<Json<ExamAccommodation>, ApiError> {
    let extra_minutes = normalise_minutes(body.extra_minutes, "extra_minutes")?;
    let break_minutes = normalise_minutes(body.break_minutes, "break_minutes")?;
    let notes = normalise_notes(body.notes.as_deref())?;

    let mut tx = access.db().begin().await?;
    let section_id = exam_section(&mut tx, exam_id).await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;

    let enrolled: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM enrollments \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
    )
    .bind(section_id)
    .bind(student_user_id)
    .fetch_one(&mut *tx)
    .await?;
    if !enrolled {
        return Err(ApiError::Unprocessable(
            "This student isn't actively enrolled in the exam's section".into(),
        ));
    }

    sqlx::query(
        "INSERT INTO exam_accommodations \
             (exam_id, student_user_id, extra_minutes, break_minutes, notes, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (exam_id, student_user_id) DO UPDATE SET \
             extra_minutes = excluded.extra_minutes, \
             break_minutes = excluded.break_minutes, \
             notes = excluded.notes, \
             updated_at = now()",
    )
    .bind(exam_id)
    .bind(student_user_id)
    .bind(extra_minutes)
    .bind(break_minutes)
    .bind(&notes)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    let accommodation = sqlx::query_as(accommodation_select!(
        "WHERE ea.exam_id = $1 AND ea.student_user_id = $2"
    ))
    .bind(exam_id)
    .bind(student_user_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(accommodation))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ModerationNote {
    pub id: Uuid,
    pub student_user_id: Option<Uuid>,
    pub student_display_name: Option<String>,
    pub flagged: bool,
    pub note: String,
    pub created_by_name: Option<String>,
    pub created_at: String,
}

/// `SELECT` for [`ModerationNote`] followed by the given clause.
macro_rules! moderation_note_select {
    ($rest:literal) => {
        concat!(
            "SELECT n.id, n.student_user_id, su.display_name AS student_display_name, \
             n.flagged, n.note, cu.display_name AS created_by_name, \
             to_json(n.created_at) #>> '{}' AS created_at \
             FROM exam_moderation_notes n \
             LEFT JOIN users su ON su.id = n.student_user_id \
             LEFT JOIN users cu ON cu.id = n.created_by ",
            $rest
        )
    };
}

/// An exam's invigilator notes/incident log, newest first.
#[utoipa::path(
    get,
    path = "/v1/exams/{id}/moderation-notes",
    tag = "exams",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Exam id")),
    responses(
        (status = 200, description = "Notes (empty where none exist)", body = [ModerationNote]),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such exam", body = ProblemDetails)
    )
)]
async fn list_moderation_notes(
    access: Access,
    Path(exam_id): Path<Uuid>,
) -> Result<Json<Vec<ModerationNote>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let section_id = exam_section(&mut conn, exam_id).await?;
    let resource = section_resource(&mut conn, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;
    let notes = sqlx::query_as(moderation_note_select!(
        "WHERE n.exam_id = $1 ORDER BY n.created_at DESC"
    ))
    .bind(exam_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(notes))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddModerationNoteBody {
    pub student_user_id: Option<Uuid>,
    #[serde(default)]
    pub flagged: bool,
    pub note: String,
}

/// Adds an invigilator note or incident flag to an exam, optionally
/// tied to one student. Append-only -- there's no edit/delete.
#[utoipa::path(
    post,
    path = "/v1/exams/{id}/moderation-notes",
    tag = "exams",
    security(("bearer" = [])),
    request_body = AddModerationNoteBody,
    params(("id" = Uuid, Path, description = "Exam id")),
    responses(
        (status = 201, description = "Added", body = ModerationNote),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such exam", body = ProblemDetails),
        (status = 422, description = "Blank note, or the student isn't actively enrolled", body = ProblemDetails)
    )
)]
async fn add_moderation_note(
    access: Access,
    Path(exam_id): Path<Uuid>,
    Json(body): Json<AddModerationNoteBody>,
) -> Result<(axum::http::StatusCode, Json<ModerationNote>), ApiError> {
    let note = body.note.trim();
    if note.is_empty() {
        return Err(ApiError::Unprocessable("Enter a note".into()));
    }
    if note.chars().count() > 2000 {
        return Err(ApiError::Unprocessable(
            "Notes must be at most 2000 characters".into(),
        ));
    }

    let mut tx = access.db().begin().await?;
    let section_id = exam_section(&mut tx, exam_id).await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;

    if let Some(student_user_id) = body.student_user_id {
        let enrolled: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM enrollments \
             WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
        )
        .bind(section_id)
        .bind(student_user_id)
        .fetch_one(&mut *tx)
        .await?;
        if !enrolled {
            return Err(ApiError::Unprocessable(
                "This student isn't actively enrolled in the exam's section".into(),
            ));
        }
    }

    let id = new_id();
    sqlx::query(
        "INSERT INTO exam_moderation_notes \
             (id, exam_id, student_user_id, flagged, note, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(exam_id)
    .bind(body.student_user_id)
    .bind(body.flagged)
    .bind(note)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    let created: ModerationNote = sqlx::query_as(moderation_note_select!("WHERE n.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((axum::http::StatusCode::CREATED, Json(created)))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MyExam {
    pub id: Uuid,
    pub section_id: Uuid,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    pub title: String,
    /// `YYYY-MM-DD`.
    pub exam_date: String,
    /// `HH:MM`.
    pub starts_at: String,
    /// `HH:MM`.
    pub ends_at: String,
    pub room: Option<String>,
    /// `null` if no seat has been assigned yet.
    pub seat_number: Option<String>,
    /// From this student's own accommodation, if any (0 otherwise).
    pub extra_minutes: i32,
    pub break_minutes: i32,
    /// `ends_at` plus `extra_minutes` -- equal to `ends_at` when there's no
    /// accommodation. Informational only: exams here schedule a time slot,
    /// there's no live exam-taking timer to actually extend.
    pub effective_ends_at: String,
}

/// The signed-in student's own upcoming exams, across every actively
/// enrolled section, soonest first.
#[utoipa::path(
    get,
    path = "/v1/me/exams",
    tag = "exams",
    security(("bearer" = [])),
    responses((status = 200, description = "Upcoming exams", body = [MyExam]))
)]
async fn my_exams(access: Access) -> Result<Json<Vec<MyExam>>, ApiError> {
    let exams = sqlx::query_as(
        "SELECT e.id, e.section_id, s.code AS section_code, c.code AS course_code, \
         c.title AS course_title, e.title, \
         to_char(e.exam_date, 'YYYY-MM-DD') AS exam_date, \
         to_char(e.starts_at, 'HH24:MI') AS starts_at, \
         to_char(e.ends_at, 'HH24:MI') AS ends_at, e.room, es.seat_number, \
         coalesce(ea.extra_minutes, 0) AS extra_minutes, \
         coalesce(ea.break_minutes, 0) AS break_minutes, \
         to_char(e.ends_at + make_interval(mins => coalesce(ea.extra_minutes, 0)), 'HH24:MI') \
             AS effective_ends_at \
         FROM exams e \
         JOIN sections s ON s.id = e.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN enrollments en ON en.section_id = e.section_id \
           AND en.student_user_id = $1 AND en.status = 'active' \
         LEFT JOIN exam_seats es ON es.exam_id = e.id AND es.student_user_id = $1 \
         LEFT JOIN exam_accommodations ea ON ea.exam_id = e.id AND ea.student_user_id = $1 \
         WHERE e.exam_date >= current_date \
         ORDER BY e.exam_date, e.starts_at",
    )
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(exams))
}

/// The signed-in student's past exams, newest first.
#[utoipa::path(
    get,
    path = "/v1/me/exams/history",
    tag = "exams",
    security(("bearer" = [])),
    responses((status = 200, description = "Past exams", body = [MyExam]))
)]
async fn my_exam_history(access: Access) -> Result<Json<Vec<MyExam>>, ApiError> {
    let exams = sqlx::query_as(
        "SELECT e.id, e.section_id, s.code AS section_code, c.code AS course_code, \
         c.title AS course_title, e.title, \
         to_char(e.exam_date, 'YYYY-MM-DD') AS exam_date, \
         to_char(e.starts_at, 'HH24:MI') AS starts_at, \
         to_char(e.ends_at, 'HH24:MI') AS ends_at, e.room, es.seat_number, \
         coalesce(ea.extra_minutes, 0) AS extra_minutes, \
         coalesce(ea.break_minutes, 0) AS break_minutes, \
         to_char(e.ends_at + make_interval(mins => coalesce(ea.extra_minutes, 0)), 'HH24:MI') \
             AS effective_ends_at \
         FROM exams e \
         JOIN sections s ON s.id = e.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN enrollments en ON en.section_id = e.section_id \
           AND en.student_user_id = $1 \
         LEFT JOIN exam_seats es ON es.exam_id = e.id AND es.student_user_id = $1 \
         LEFT JOIN exam_accommodations ea ON ea.exam_id = e.id AND ea.student_user_id = $1 \
         WHERE e.exam_date < current_date \
         ORDER BY e.exam_date DESC, e.starts_at DESC \
         LIMIT 100",
    )
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(exams))
}

/// Generates a printable A4 Exam Admit Card / Hall Ticket PDF listing the
/// student's identity and upcoming exam schedule with room and seat assignments.
#[utoipa::path(
    get,
    path = "/v1/me/exams/admit-card",
    tag = "exams",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Admit card PDF", content_type = "application/pdf"),
        (status = 404, description = "Caller has no student record", body = ProblemDetails)
    )
)]
async fn my_exam_admit_card(access: Access) -> Result<axum::response::Response, ApiError> {
    use axum::http::header;
    use axum::response::IntoResponse;
    use printpdf::{
        BuiltinFont, Mm, Op, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt,
        TextItem, TextMatrix,
    };

    let student: Option<(String, String)> = sqlx::query_as(
        "SELECT u.display_name, st.student_id \
         FROM students st \
         JOIN users u ON u.id = st.user_id \
         WHERE st.user_id = $1",
    )
    .bind(access.user_id())
    .fetch_optional(access.db())
    .await?;
    let Some((student_name, student_id)) = student else {
        return Err(ApiError::NotFound("Student record not found".into()));
    };

    let exams: Vec<MyExam> = sqlx::query_as(
        "SELECT e.id, e.section_id, s.code AS section_code, c.code AS course_code, \
         c.title AS course_title, e.title, \
         to_char(e.exam_date, 'YYYY-MM-DD') AS exam_date, \
         to_char(e.starts_at, 'HH24:MI') AS starts_at, \
         to_char(e.ends_at, 'HH24:MI') AS ends_at, e.room, es.seat_number, \
         coalesce(ea.extra_minutes, 0) AS extra_minutes, \
         coalesce(ea.break_minutes, 0) AS break_minutes, \
         to_char(e.ends_at + make_interval(mins => coalesce(ea.extra_minutes, 0)), 'HH24:MI') \
             AS effective_ends_at \
         FROM exams e \
         JOIN sections s ON s.id = e.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN enrollments en ON en.section_id = e.section_id \
           AND en.student_user_id = $1 AND en.status = 'active' \
         LEFT JOIN exam_seats es ON es.exam_id = e.id AND es.student_user_id = $1 \
         LEFT JOIN exam_accommodations ea ON ea.exam_id = e.id AND ea.student_user_id = $1 \
         WHERE e.exam_date >= current_date \
         ORDER BY e.exam_date, e.starts_at",
    )
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;

    let mut ops = vec![Op::StartTextSection];
    let mut add_line = |x: f32, y: f32, font: BuiltinFont, size: f32, text: String| {
        ops.push(Op::SetFont {
            font: PdfFontHandle::Builtin(font),
            size: Pt(size),
        });
        let pos = Point::new(Mm(x), Mm(y));
        ops.push(Op::SetTextMatrix {
            matrix: TextMatrix::Translate(pos.x, pos.y),
        });
        ops.push(Op::ShowText {
            items: vec![TextItem::Text(text)],
        });
    };

    let mut y: f32 = 275.0;
    add_line(20.0, y, BuiltinFont::HelveticaBold, 18.0, "EXAM ADMIT CARD / HALL TICKET".to_owned());
    y -= 10.0;
    add_line(20.0, y, BuiltinFont::HelveticaBold, 11.0, format!("Student: {student_name}  ({student_id})"));
    y -= 8.0;
    add_line(
        20.0,
        y,
        BuiltinFont::Helvetica,
        9.5,
        "Please bring this admit card and your student ID to every exam hall.".to_owned(),
    );
    y -= 12.0;

    if exams.is_empty() {
        add_line(20.0, y, BuiltinFont::Helvetica, 10.5, "No upcoming exams scheduled.".to_owned());
    } else {
        add_line(
            20.0,
            y,
            BuiltinFont::HelveticaBold,
            10.0,
            "Date & Time | Course | Exam | Room | Seat".to_owned(),
        );
        y -= 7.0;
        for exam in exams.iter().take(28) {
            let room = exam.room.as_deref().unwrap_or("TBA");
            let seat = exam.seat_number.as_deref().unwrap_or("TBA");
            let acc = if exam.extra_minutes > 0 || exam.break_minutes > 0 {
                format!(" (+{}m/+{}m brk)", exam.extra_minutes, exam.break_minutes)
            } else {
                String::new()
            };
            let line = format!(
                "{} {}-{} | {} | {} | Rm {} | Seat {}{}",
                exam.exam_date,
                exam.starts_at,
                exam.effective_ends_at,
                exam.course_code,
                exam.title,
                room,
                seat,
                acc,
            );
            add_line(20.0, y, BuiltinFont::Helvetica, 9.0, line);
            y -= 7.0;
            if y < 20.0 {
                break;
            }
        }
    }

    ops.push(Op::EndTextSection);
    let mut doc = PdfDocument::new("Exam Admit Card");
    let page = PdfPage::new(Mm(210.0), Mm(297.0), ops);
    let doc = doc.with_pages(vec![page]);
    let bytes = doc.save(&PdfSaveOptions::default(), &mut Vec::new());

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"exam-admit-card.pdf\"",
            ),
        ],
        bytes,
    )
        .into_response())
}

