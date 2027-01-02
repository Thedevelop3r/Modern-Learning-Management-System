//! Enrolment: a student's membership in a section (PLAN.md §6).
//!
//! Enrolment attaches to the section, the same granularity role assignments,
//! timetable periods, course content and attendance use. A drop keeps the
//! row (status `dropped`) instead of deleting it, so past terms stay on the
//! record; `enrollment.manage` is required at the section.

use axum::Json;
use axum::extract::{Path, Query};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::keys;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Connection, PgConnection};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::courses::section_resource;
use crate::csv_import::{self, Record};
use crate::students;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_section_enrollments, enroll_student))
        .routes(routes!(import_enrollments))
        .routes(routes!(drop_enrollment))
        .routes(routes!(complete_enrollment))
        .routes(routes!(list_student_enrollments))
        .routes(routes!(my_enrollments))
        .routes(routes!(my_enrollment_requests, create_enrollment_request))
        .routes(routes!(list_enrollment_requests))
        .routes(routes!(approve_enrollment_request))
        .routes(routes!(reject_enrollment_request))
        .routes(routes!(available_sections))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Enrollment {
    pub id: Uuid,
    pub section_id: Uuid,
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    /// `active`, `dropped` or `completed`.
    pub status: String,
    pub enrolled_at: String,
    pub dropped_at: Option<String>,
}

/// `SELECT` for [`Enrollment`] followed by the given clause.
macro_rules! enrollment_select {
    ($rest:literal) => {
        concat!(
            "SELECT e.id, e.section_id, e.student_user_id, st.student_id, u.display_name, \
             e.status, to_json(e.enrolled_at) #>> '{}' AS enrolled_at, \
             to_json(e.dropped_at) #>> '{}' AS dropped_at \
             FROM enrollments e \
             JOIN students st ON st.user_id = e.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct EnrollmentWithSection {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub enrollment: Enrollment,
    pub offering_id: Uuid,
    #[schema(example = "A")]
    pub section_code: String,
    pub course_id: Uuid,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    pub term_id: Uuid,
    pub term_name: String,
}

/// `SELECT` for [`EnrollmentWithSection`] followed by the given clause.
macro_rules! enrollment_with_section_select {
    ($rest:literal) => {
        concat!(
            "SELECT e.id, e.section_id, e.student_user_id, st.student_id, u.display_name, \
             e.status, to_json(e.enrolled_at) #>> '{}' AS enrolled_at, \
             to_json(e.dropped_at) #>> '{}' AS dropped_at, \
             s.offering_id, s.code AS section_code, c.id AS course_id, c.code AS course_code, \
             c.title AS course_title, o.term_id, t.name AS term_name \
             FROM enrollments e \
             JOIN students st ON st.user_id = e.student_user_id \
             JOIN users u ON u.id = st.user_id \
             JOIN sections s ON s.id = e.section_id \
             JOIN course_offerings o ON o.id = s.offering_id \
             JOIN courses c ON c.id = o.course_id \
             JOIN terms t ON t.id = o.term_id ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct EnrollmentQuery {
    /// `active` (default), `dropped`, `completed`, or omit for every status.
    pub status: Option<String>,
}

fn status_filter(status: &Option<String>) -> Option<&str> {
    match status.as_deref() {
        None => Some("active"),
        Some("all") => None,
        Some(other) => Some(other),
    }
}

/// A section's roster, by student ID. Defaults to active enrolments.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/enrollments",
    tag = "enrolment",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id"), EnrollmentQuery),
    responses(
        (status = 200, description = "Enrolments", body = [Enrollment]),
        (status = 403, description = "Missing user.view or enrollment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_section_enrollments(
    access: Access,
    Path(section_id): Path<Uuid>,
    Query(query): Query<EnrollmentQuery>,
) -> Result<Json<Vec<Enrollment>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    if !access.allows(keys::USER_VIEW, &resource)
        && !access.allows(keys::ENROLLMENT_MANAGE, &resource)
    {
        return Err(forbidden());
    }
    let enrollments = sqlx::query_as(enrollment_select!(
        "WHERE e.section_id = $1 AND ($2::text IS NULL OR e.status = $2) \
         ORDER BY st.student_id"
    ))
    .bind(section_id)
    .bind(status_filter(&query.status))
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(enrollments))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EnrollBody {
    pub student_user_id: Uuid,
}

const CAPACITY_CONFLICT: &str = "The section is at capacity";
const ALREADY_ENROLLED: &str = "The student is already enrolled in this section";

async fn has_completed_prerequisite(
    conn: &mut PgConnection,
    section_id: Uuid,
    student_user_id: Uuid,
) -> Result<bool, ApiError> {
    let prerequisite_course_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT c.prerequisite_course_id FROM sections s \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id WHERE s.id = $1",
    )
    .bind(section_id)
    .fetch_one(&mut *conn)
    .await?;
    let Some(prerequisite_course_id) = prerequisite_course_id else {
        return Ok(true);
    };
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM enrollments e \
         JOIN sections s ON s.id = e.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         WHERE e.student_user_id = $1 AND o.course_id = $2 AND e.status = 'completed')",
    )
    .bind(student_user_id)
    .bind(prerequisite_course_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(Into::into)
}

/// The capacity/standing-checked insert both direct enrolment and an
/// approved add-request share; does not commit or record an audit entry.
async fn insert_enrollment(
    tx: &mut PgConnection,
    section_id: Uuid,
    student_user_id: Uuid,
) -> Result<Uuid, ApiError> {
    // Serialises concurrent enrolments against the section's capacity.
    let row: Option<(Option<i32>,)> =
        sqlx::query_as("SELECT capacity FROM sections WHERE id = $1 FOR UPDATE")
            .bind(section_id)
            .fetch_optional(&mut *tx)
            .await?;
    let capacity = row
        .ok_or_else(|| ApiError::NotFound("No such section".into()))?
        .0;

    let standing: Option<String> =
        sqlx::query_scalar("SELECT status FROM students WHERE user_id = $1")
            .bind(student_user_id)
            .fetch_optional(&mut *tx)
            .await?;
    match standing.as_deref() {
        None => return Err(ApiError::Unprocessable("No such student".into())),
        Some("active") => {}
        Some(_) => {
            return Err(ApiError::Unprocessable(
                "The student isn't in active standing".into(),
            ));
        }
    }

    if !has_completed_prerequisite(tx, section_id, student_user_id).await? {
        return Err(ApiError::Unprocessable(
            "The student hasn't completed the prerequisite course".into(),
        ));
    }

    if let Some(capacity) = capacity {
        let enrolled: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM enrollments WHERE section_id = $1 AND status = 'active'",
        )
        .bind(section_id)
        .fetch_one(&mut *tx)
        .await?;
        if enrolled >= i64::from(capacity) {
            return Err(ApiError::Conflict(CAPACITY_CONFLICT.into()));
        }
    }

    let id = new_id();
    sqlx::query("INSERT INTO enrollments (id, section_id, student_user_id) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(section_id)
        .bind(student_user_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ApiError::Conflict(ALREADY_ENROLLED.into())
            }
            _ => err.into(),
        })?;
    Ok(id)
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/enrollments",
    tag = "enrolment",
    security(("bearer" = [])),
    request_body = EnrollBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Enrolled", body = Enrollment),
        (status = 403, description = "Missing enrollment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Already enrolled, or the section is full", body = ProblemDetails),
        (status = 422, description = "No such student, or the student isn't in active standing", body = ProblemDetails)
    )
)]
async fn enroll_student(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<EnrollBody>,
) -> Result<(StatusCode, Json<Enrollment>), ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ENROLLMENT_MANAGE, &resource)?;

    let id = insert_enrollment(&mut tx, section_id, body.student_user_id).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "enrollment.created",
        "enrollment",
        &id.to_string(),
        json!({ "section_id": section_id, "student_user_id": body.student_user_id }),
    )
    .await?;
    let enrollment = sqlx::query_as(enrollment_select!("WHERE e.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(enrollment)))
}

const IMPORT_COLUMNS: &[&str] = &["student_id"];

#[derive(Debug, Deserialize, IntoParams)]
pub struct EnrollImportQuery {
    /// Validate and show the results without saving (default `true`).
    pub dry_run: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EnrollImportReport {
    /// Every row succeeded and this wasn't a dry run.
    pub committed: bool,
    pub rows: Vec<EnrollImportRow>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EnrollImportRow {
    /// Line in the file where the row starts (the header is line 1).
    pub line: usize,
    /// The enrolment as created (or as it would be); `null` for failed rows.
    pub enrollment: Option<Enrollment>,
    pub errors: Vec<String>,
}

/// Bulk enrolment from CSV: a header row with `student_id`, the school's own
/// generated ID for each active student to enrol in this section. Same
/// capacity and already-enrolled rules as [`enroll_student`]. See
/// [`crate::csv_import`] for dry runs and rollback.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/enrollments/import",
    tag = "enrolment",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id"), EnrollImportQuery),
    request_body(content = String, content_type = "text/csv"),
    responses(
        (status = 200, description = "Per-row results; `committed` says whether the enrolments were saved", body = EnrollImportReport),
        (status = 403, description = "Missing enrollment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Unreadable file, unknown or missing columns, or too many rows", body = ProblemDetails)
    )
)]
async fn import_enrollments(
    access: Access,
    Path(section_id): Path<Uuid>,
    Query(query): Query<EnrollImportQuery>,
    body: String,
) -> Result<Json<EnrollImportReport>, ApiError> {
    let dry_run = query.dry_run.unwrap_or(true);
    let rows = csv_import::parse(&body, IMPORT_COLUMNS, "student_id")?;

    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ENROLLMENT_MANAGE, &resource)?;

    let mut report = Vec::with_capacity(rows.len());
    for row in &rows {
        let result = import_enrollment_row(&mut tx, section_id, row).await?;
        report.push(result.unwrap_or_else(|errors| EnrollImportRow {
            line: row.line,
            enrollment: None,
            errors,
        }));
    }

    let enrolled = report.iter().filter(|row| row.errors.is_empty()).count();
    let committed = !dry_run && enrolled == rows.len();
    if committed {
        audit::record(
            &mut tx,
            access.user_id(),
            "enrollment.imported",
            "section",
            &section_id.to_string(),
            json!({ "count": enrolled }),
        )
        .await?;
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(Json(EnrollImportReport {
        committed,
        rows: report,
    }))
}

/// Enrols one row in a savepoint. Row problems come back as `Ok(Err(..))`;
/// database and other internal failures abort the import.
async fn import_enrollment_row(
    conn: &mut PgConnection,
    section_id: Uuid,
    row: &Record,
) -> Result<Result<EnrollImportRow, Vec<String>>, ApiError> {
    let student_id = row.text("student_id");
    let mut savepoint = conn.begin().await?;

    let user_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM students WHERE student_id = $1 AND status = 'active'",
    )
    .bind(student_id)
    .fetch_optional(&mut *savepoint)
    .await?;
    let Some(user_id) = user_id else {
        savepoint.rollback().await?;
        return Ok(Err(vec![format!("No active student with ID {student_id}")]));
    };

    if !has_completed_prerequisite(&mut savepoint, section_id, user_id).await? {
        savepoint.rollback().await?;
        return Ok(Err(vec![
            "The student hasn't completed the prerequisite course".into(),
        ]));
    }

    let capacity_row: Option<(Option<i32>,)> =
        sqlx::query_as("SELECT capacity FROM sections WHERE id = $1 FOR UPDATE")
            .bind(section_id)
            .fetch_optional(&mut *savepoint)
            .await?;
    if let Some(capacity) = capacity_row.and_then(|row| row.0) {
        let enrolled: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM enrollments WHERE section_id = $1 AND status = 'active'",
        )
        .bind(section_id)
        .fetch_one(&mut *savepoint)
        .await?;
        if enrolled >= i64::from(capacity) {
            savepoint.rollback().await?;
            return Ok(Err(vec![CAPACITY_CONFLICT.to_owned()]));
        }
    }

    let id = new_id();
    let inserted = sqlx::query(
        "INSERT INTO enrollments (id, section_id, student_user_id) VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(section_id)
    .bind(user_id)
    .execute(&mut *savepoint)
    .await;
    if let Err(err) = inserted {
        savepoint.rollback().await?;
        return match &err {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                Ok(Err(vec![ALREADY_ENROLLED.to_owned()]))
            }
            _ => Err(err.into()),
        };
    }
    let enrollment = sqlx::query_as(enrollment_select!("WHERE e.id = $1"))
        .bind(id)
        .fetch_one(&mut *savepoint)
        .await?;
    savepoint.commit().await?;
    Ok(Ok(EnrollImportRow {
        line: row.line,
        enrollment: Some(enrollment),
        errors: Vec::new(),
    }))
}

/// The active-enrolment-required update both direct dropping and an
/// approved drop-request share; does not commit or record an audit entry.
async fn mark_dropped(
    tx: &mut PgConnection,
    section_id: Uuid,
    student_user_id: Uuid,
) -> Result<(), ApiError> {
    let updated = sqlx::query(
        "UPDATE enrollments SET status = 'dropped', dropped_at = now(), updated_at = now() \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active'",
    )
    .bind(section_id)
    .bind(student_user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(ApiError::NotFound(
            "No active enrolment for this student in this section".into(),
        ));
    }
    Ok(())
}

#[utoipa::path(
    delete,
    path = "/v1/sections/{id}/enrollments/{student_id}",
    tag = "enrolment",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Section id"),
        ("student_id" = Uuid, Path, description = "Student's user id")
    ),
    responses(
        (status = 204, description = "Dropped (the record is kept, marked dropped)"),
        (status = 403, description = "Missing enrollment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No active enrolment for this student in this section", body = ProblemDetails)
    )
)]
async fn drop_enrollment(
    access: Access,
    Path((section_id, student_user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ENROLLMENT_MANAGE, &resource)?;
    mark_dropped(&mut tx, section_id, student_user_id).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "enrollment.dropped",
        "enrollment",
        &section_id.to_string(),
        json!({ "student_user_id": student_user_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Marks an enrolment `completed`: a course-level prerequisite (see
/// [`insert_enrollment`]) can only be satisfied this way, and this is
/// currently the only path that ever sets that status -- there is no
/// automatic completion at term end.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/enrollments/{student_id}/complete",
    tag = "enrolment",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Section id"),
        ("student_id" = Uuid, Path, description = "Student's user id")
    ),
    responses(
        (status = 204, description = "Marked completed"),
        (status = 403, description = "Missing enrollment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No active enrolment for this student in this section", body = ProblemDetails)
    )
)]
async fn complete_enrollment(
    access: Access,
    Path((section_id, student_user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ENROLLMENT_MANAGE, &resource)?;
    let updated = sqlx::query(
        "UPDATE enrollments SET status = 'completed', updated_at = now() \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active'",
    )
    .bind(section_id)
    .bind(student_user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(ApiError::NotFound(
            "No active enrolment for this student in this section".into(),
        ));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "enrollment.completed",
        "enrollment",
        &section_id.to_string(),
        json!({ "student_user_id": student_user_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A student's enrolment history, most recent first.
#[utoipa::path(
    get,
    path = "/v1/students/{id}/enrollments",
    tag = "enrolment",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student's user id")),
    responses(
        (status = 200, description = "Enrolments", body = [EnrollmentWithSection]),
        (status = 403, description = "Missing user.view or student.admit there", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn list_student_enrollments(
    access: Access,
    Path(student_user_id): Path<Uuid>,
) -> Result<Json<Vec<EnrollmentWithSection>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = students::fetch_student(&mut conn, student_user_id).await?;
    if !students::can_view(&access, &students::student_resource(&student)) {
        return Err(forbidden());
    }
    let enrollments = sqlx::query_as(enrollment_with_section_select!(
        "WHERE e.student_user_id = $1 ORDER BY e.enrolled_at DESC"
    ))
    .bind(student_user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(enrollments))
}

/// The signed-in student's own enrolments (empty for other accounts).
#[utoipa::path(
    get,
    path = "/v1/me/enrollments",
    tag = "enrolment",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Enrolments", body = [EnrollmentWithSection])
    )
)]
async fn my_enrollments(access: Access) -> Result<Json<Vec<EnrollmentWithSection>>, ApiError> {
    let enrollments = sqlx::query_as(enrollment_with_section_select!(
        "WHERE e.student_user_id = $1 ORDER BY e.enrolled_at DESC"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(enrollments))
}

/// An add or drop request awaiting (or having received) review (PLAN.md
/// §6: "add/drop with approvals"). Approving one performs
/// the actual add/drop through [`insert_enrollment`]/[`mark_dropped`] --
/// the same core logic direct staff management already uses -- rather than
/// duplicating the capacity/standing/active-enrolment rules a second time.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct EnrollmentRequest {
    pub id: Uuid,
    /// `add` or `drop`.
    pub kind: String,
    pub section_id: Uuid,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    pub reason: String,
    /// `pending`, `approved` or `rejected`.
    pub state: String,
    pub reviewed_by: Option<Uuid>,
    pub reviewed_at: Option<String>,
    pub review_note: Option<String>,
    pub created_at: String,
}

/// `SELECT` for [`EnrollmentRequest`] followed by the given clause.
macro_rules! request_select {
    ($rest:literal) => {
        concat!(
            "SELECT r.id, r.kind, r.section_id, s.code AS section_code, \
             c.code AS course_code, c.title AS course_title, \
             r.student_user_id, st.student_id, u.display_name, r.reason, r.state, \
             r.reviewed_by, to_json(r.reviewed_at) #>> '{}' AS reviewed_at, \
             r.review_note, to_json(r.created_at) #>> '{}' AS created_at \
             FROM enrollment_requests r \
             JOIN sections s ON s.id = r.section_id \
             JOIN course_offerings o ON o.id = s.offering_id \
             JOIN courses c ON c.id = o.course_id \
             JOIN students st ON st.user_id = r.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

fn normalise_request_reason(reason: &str) -> Result<String, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 1000 {
        return Err(ApiError::Unprocessable(
            "reason must be 1-1000 characters".into(),
        ));
    }
    Ok(reason.to_owned())
}

fn normalise_review_note(note: &str) -> Result<String, ApiError> {
    let note = note.trim();
    if note.is_empty() || note.chars().count() > 1000 {
        return Err(ApiError::Unprocessable(
            "note must be 1-1000 characters".into(),
        ));
    }
    Ok(note.to_owned())
}

const ALREADY_REQUESTED: &str = "There is already a pending request for this section";

/// The signed-in student's own add/drop requests, newest first.
#[utoipa::path(
    get,
    path = "/v1/me/enrollment-requests",
    tag = "enrolment",
    security(("bearer" = [])),
    responses((status = 200, description = "Requests", body = [EnrollmentRequest]))
)]
async fn my_enrollment_requests(access: Access) -> Result<Json<Vec<EnrollmentRequest>>, ApiError> {
    let requests = sqlx::query_as(request_select!(
        "WHERE r.student_user_id = $1 ORDER BY r.created_at DESC"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(requests))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AvailableSection {
    pub section_id: Uuid,
    pub section_code: String,
    pub course_id: Uuid,
    pub course_code: String,
    pub course_title: String,
    pub term_name: String,
    pub capacity: Option<i32>,
    pub enrolled_count: i64,
}

/// Sections in the current academic year (or all terms when no current year is
/// flagged) that a student can browse when requesting self-enrollment.
#[utoipa::path(
    get,
    path = "/v1/me/available-sections",
    tag = "enrolment",
    security(("bearer" = [])),
    responses((status = 200, description = "Available course sections", body = [AvailableSection]))
)]
async fn available_sections(access: Access) -> Result<Json<Vec<AvailableSection>>, ApiError> {
    let rows: Vec<AvailableSection> = sqlx::query_as(
        "SELECT s.id AS section_id, s.code AS section_code, \
                c.id AS course_id, c.code AS course_code, c.title AS course_title, \
                t.name AS term_name, s.capacity, \
                (SELECT COUNT(*) FROM enrollments e \
                 WHERE e.section_id = s.id AND e.status = 'active') AS enrolled_count \
         FROM sections s \
         JOIN course_offerings co ON co.id = s.offering_id \
         JOIN courses c ON c.id = co.course_id \
         JOIN terms t ON t.id = co.term_id \
         JOIN academic_years ay ON ay.id = t.academic_year_id \
         WHERE (ay.is_current = true OR NOT EXISTS (SELECT 1 FROM academic_years WHERE is_current = true)) \
         ORDER BY c.code, s.code",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateEnrollmentRequestBody {
    /// `add` or `drop`.
    #[schema(example = "add")]
    pub kind: String,
    pub section_id: Uuid,
    #[schema(example = "Switching electives before the deadline")]
    pub reason: String,
}

/// Requests to add or drop a section. Anyone with a student record may
/// request for themselves; the actual add/drop happens on approval, not
/// here, so this never checks capacity or active-enrolment status.
#[utoipa::path(
    post,
    path = "/v1/me/enrollment-requests",
    tag = "enrolment",
    security(("bearer" = [])),
    request_body = CreateEnrollmentRequestBody,
    responses(
        (status = 201, description = "Created", body = EnrollmentRequest),
        (status = 409, description = "A pending request for this section already exists", body = ProblemDetails),
        (status = 422, description = "Invalid kind or reason, no such section, or the caller has no student record", body = ProblemDetails)
    )
)]
async fn create_enrollment_request(
    access: Access,
    Json(body): Json<CreateEnrollmentRequestBody>,
) -> Result<(StatusCode, Json<EnrollmentRequest>), ApiError> {
    if body.kind != "add" && body.kind != "drop" {
        return Err(ApiError::Unprocessable("kind must be add or drop".into()));
    }
    let reason = normalise_request_reason(&body.reason)?;
    let mut conn = access.db().acquire().await?;
    students::fetch_student(&mut conn, access.user_id())
        .await
        .map_err(|_| {
            ApiError::Unprocessable("Only students can request enrolment changes".into())
        })?;

    let id = new_id();
    sqlx::query(
        "INSERT INTO enrollment_requests (id, kind, section_id, student_user_id, reason) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(&body.kind)
    .bind(body.section_id)
    .bind(access.user_id())
    .bind(&reason)
    .execute(&mut *conn)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict(ALREADY_REQUESTED.into())
        }
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            ApiError::Unprocessable("No such section".into())
        }
        _ => err.into(),
    })?;
    let request = sqlx::query_as(request_select!("WHERE r.id = $1"))
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    Ok((StatusCode::CREATED, Json(request)))
}

#[derive(Debug, Deserialize, IntoParams)]
struct EnrollmentRequestQuery {
    section_id: Option<Uuid>,
    /// `pending`, `approved` or `rejected`. Every state when omitted.
    state: Option<String>,
}

/// Requests the caller holds `enrollment.manage` over, newest first.
#[utoipa::path(
    get,
    path = "/v1/enrollment-requests",
    tag = "enrolment",
    security(("bearer" = [])),
    params(EnrollmentRequestQuery),
    responses((status = 200, description = "Requests", body = [EnrollmentRequest]))
)]
async fn list_enrollment_requests(
    access: Access,
    Query(query): Query<EnrollmentRequestQuery>,
) -> Result<Json<Vec<EnrollmentRequest>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let rows: Vec<EnrollmentRequest> = sqlx::query_as(request_select!(
        "WHERE ($1::uuid IS NULL OR r.section_id = $1) \
           AND ($2::text IS NULL OR r.state = $2) \
         ORDER BY r.created_at DESC"
    ))
    .bind(query.section_id)
    .bind(query.state)
    .fetch_all(&mut *conn)
    .await?;
    let mut allowed = Vec::with_capacity(rows.len());
    for row in rows {
        let resource = section_resource(&mut conn, row.section_id).await?;
        if access.allows(keys::ENROLLMENT_MANAGE, &resource) {
            allowed.push(row);
        }
    }
    Ok(Json(allowed))
}

/// A pending request's section (for the permission check) and student.
///
/// 404 when no request with this id exists at all; 409 when it exists but
/// isn't pending any more (already approved or rejected) -- the caller's
/// own `state = 'pending'` UPDATE below is still needed to catch the race
/// against a second reviewer between this check and that write.
async fn fetch_pending_request(
    conn: &mut PgConnection,
    request_id: Uuid,
) -> Result<(Uuid, Uuid, String), ApiError> {
    let row: Option<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT section_id, student_user_id, kind, state FROM enrollment_requests \
         WHERE id = $1",
    )
    .bind(request_id)
    .fetch_optional(&mut *conn)
    .await?;
    let (section_id, student_user_id, kind, state) =
        row.ok_or_else(|| ApiError::NotFound("No such enrolment request".into()))?;
    if state != "pending" {
        return Err(ApiError::Conflict(
            "This request has already been reviewed".into(),
        ));
    }
    Ok((section_id, student_user_id, kind))
}

/// Approves the request: performs the add or drop, then marks it approved
/// in the same transaction. If the underlying add/drop fails (capacity
/// full, no longer active, no active enrolment to drop), the request stays
/// pending -- the error explains why, and the reviewer can reject it
/// instead once they've seen it.
#[utoipa::path(
    post,
    path = "/v1/enrollment-requests/{id}/approve",
    tag = "enrolment",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Request id")),
    responses(
        (status = 200, description = "Approved and applied", body = EnrollmentRequest),
        (status = 403, description = "Missing enrollment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such pending request", body = ProblemDetails),
        (status = 409, description = "Already reviewed, at capacity, or already enrolled", body = ProblemDetails),
        (status = 422, description = "The student is no longer eligible, or has no active enrolment to drop", body = ProblemDetails)
    )
)]
async fn approve_enrollment_request(
    access: Access,
    Path(request_id): Path<Uuid>,
) -> Result<Json<EnrollmentRequest>, ApiError> {
    let mut tx = access.db().begin().await?;
    let (section_id, student_user_id, kind) = fetch_pending_request(&mut tx, request_id).await?;
    let resource = section_resource(&mut tx, section_id).await?;
    if !access.allows(keys::ENROLLMENT_MANAGE, &resource) {
        return Err(forbidden());
    }

    if kind == "add" {
        insert_enrollment(&mut tx, section_id, student_user_id).await?;
    } else {
        mark_dropped(&mut tx, section_id, student_user_id).await?;
    }

    let claimed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE enrollment_requests SET state = 'approved', reviewed_by = $2, reviewed_at = now() \
         WHERE id = $1 AND state = 'pending' RETURNING id",
    )
    .bind(request_id)
    .bind(access.user_id())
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
        "enrollment_request.approved",
        "enrollment_request",
        &request_id.to_string(),
        json!({ "kind": kind, "section_id": section_id, "student_user_id": student_user_id }),
    )
    .await?;
    let request = sqlx::query_as(request_select!("WHERE r.id = $1"))
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(request))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RejectEnrollmentRequestBody {
    #[schema(example = "Add/drop deadline has passed")]
    pub note: String,
}

#[utoipa::path(
    post,
    path = "/v1/enrollment-requests/{id}/reject",
    tag = "enrolment",
    security(("bearer" = [])),
    request_body = RejectEnrollmentRequestBody,
    params(("id" = Uuid, Path, description = "Request id")),
    responses(
        (status = 200, description = "Rejected", body = EnrollmentRequest),
        (status = 403, description = "Missing enrollment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such pending request", body = ProblemDetails),
        (status = 409, description = "Already reviewed", body = ProblemDetails),
        (status = 422, description = "Invalid note", body = ProblemDetails)
    )
)]
async fn reject_enrollment_request(
    access: Access,
    Path(request_id): Path<Uuid>,
    Json(body): Json<RejectEnrollmentRequestBody>,
) -> Result<Json<EnrollmentRequest>, ApiError> {
    let note = normalise_review_note(&body.note)?;
    let mut tx = access.db().begin().await?;
    let (section_id, _student_user_id, kind) = fetch_pending_request(&mut tx, request_id).await?;
    let resource = section_resource(&mut tx, section_id).await?;
    if !access.allows(keys::ENROLLMENT_MANAGE, &resource) {
        return Err(forbidden());
    }
    let claimed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE enrollment_requests SET state = 'rejected', reviewed_by = $2, reviewed_at = now(), \
         review_note = $3 WHERE id = $1 AND state = 'pending' RETURNING id",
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
        "enrollment_request.rejected",
        "enrollment_request",
        &request_id.to_string(),
        json!({ "kind": kind, "note": note }),
    )
    .await?;
    let request = sqlx::query_as(request_select!("WHERE r.id = $1"))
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
    fn request_reasons_are_validated() {
        assert!(normalise_request_reason("").is_err());
        assert!(normalise_request_reason("   ").is_err());
        assert!(normalise_request_reason(&"x".repeat(1001)).is_err());
        assert_eq!(
            normalise_request_reason("  Schedule conflict  ").expect("valid"),
            "Schedule conflict"
        );
    }

    #[test]
    fn review_notes_are_validated() {
        assert!(normalise_review_note("").is_err());
        assert!(normalise_review_note("   ").is_err());
        assert!(normalise_review_note(&"x".repeat(1001)).is_err());
        assert_eq!(
            normalise_review_note("  Deadline passed  ").expect("valid"),
            "Deadline passed"
        );
    }
}
