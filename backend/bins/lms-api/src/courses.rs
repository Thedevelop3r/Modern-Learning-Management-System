//! Courses, curricula, course offerings per term and sections (PLAN.md §6).
//!
//! A course belongs to a department (or the organisation); an offering runs a
//! course in a term; sections are the class groups of an offering. Teachers
//! and assistants of a section are role assignments scoped to it, made with
//! `POST /v1/users/{id}/roles`.

use axum::Json;
use axum::extract::{Path, Query};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts;
use crate::audit;
use crate::authz::Access;
use crate::structure::normalise_code;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_courses, create_course))
        .routes(routes!(update_course, delete_course))
        .routes(routes!(list_curriculum))
        .routes(routes!(set_curriculum_course, remove_curriculum_course))
        .routes(routes!(list_offerings, create_offering))
        .routes(routes!(delete_offering))
        .routes(routes!(list_sections, create_section))
        .routes(routes!(update_section, delete_section))
        .routes(routes!(list_section_teachers))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Course {
    pub id: Uuid,
    #[schema(example = "CS101")]
    pub code: String,
    #[schema(example = "Programming Fundamentals")]
    pub title: String,
    pub department_id: Option<Uuid>,
    /// For term GPA/CGPA weighting (`calculation.rs`).
    #[schema(example = 3.0)]
    pub credit_hours: f64,
    /// A student must have `completed` an enrolment in this course before
    /// they can be enrolled in this one (PLAN.md §6's own "prerequisites"
    /// bullet; distinct from a lesson's own `prerequisite_lesson_id`).
    pub prerequisite_course_id: Option<Uuid>,
    #[schema(example = "CS100")]
    pub prerequisite_course_code: Option<String>,
}

/// `SELECT` for [`Course`] followed by the given clause.
macro_rules! course_select {
    ($rest:literal) => {
        concat!(
            "SELECT c.id, c.code, c.title, c.department_id, c.credit_hours::float8 AS credit_hours, \
             c.prerequisite_course_id, p.code AS prerequisite_course_code \
             FROM courses c LEFT JOIN courses p ON p.id = c.prerequisite_course_id ",
            $rest
        )
    };
}

async fn fetch_course(conn: &mut PgConnection, id: Uuid) -> Result<Course, ApiError> {
    sqlx::query_as(course_select!("WHERE c.id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such course".into()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CourseBody {
    /// 1–16 letters, digits and hyphens (upper-cased).
    #[schema(example = "CS101")]
    pub code: String,
    #[schema(example = "Programming Fundamentals")]
    pub title: String,
    /// Omit for an organisation-wide course.
    pub department_id: Option<Uuid>,
    #[serde(default = "default_credit_hours")]
    #[schema(example = 3.0)]
    pub credit_hours: f64,
    /// Omit for no prerequisite.
    pub prerequisite_course_id: Option<Uuid>,
}

fn default_credit_hours() -> f64 {
    1.0
}

fn normalise_credit_hours(credit_hours: f64) -> Result<f64, ApiError> {
    if credit_hours > 0.0 && credit_hours <= 99.0 && credit_hours.is_finite() {
        Ok(credit_hours)
    } else {
        Err(ApiError::Unprocessable(
            "credit_hours must be greater than 0".into(),
        ))
    }
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct CourseQuery {
    /// Only courses of this department.
    pub department_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CurriculumCourse {
    pub course_id: Uuid,
    pub code: String,
    pub title: String,
    /// Grade level, year or semester number in the program.
    pub stage: Option<i16>,
    pub required: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CurriculumBody {
    /// 1–20; omit when the program has no stages.
    pub stage: Option<i16>,
    /// Defaults to `true`; `false` for electives.
    pub required: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Offering {
    pub id: Uuid,
    pub course_id: Uuid,
    pub course_code: String,
    pub course_title: String,
    pub department_id: Option<Uuid>,
    pub term_id: Uuid,
    pub term_name: String,
    pub academic_year_id: Uuid,
    pub section_count: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct OfferingBody {
    pub course_id: Uuid,
    pub term_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct OfferingQuery {
    /// Only offerings in this term.
    pub term_id: Option<Uuid>,
    /// Only offerings of this course.
    pub course_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Section {
    pub id: Uuid,
    pub offering_id: Uuid,
    #[schema(example = "A")]
    pub code: String,
    pub campus_id: Option<Uuid>,
    pub capacity: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SectionBody {
    /// 1–16 letters, digits and hyphens (upper-cased), unique in the offering.
    #[schema(example = "A")]
    pub code: String,
    /// Where the section meets; must match the course department's campus.
    pub campus_id: Option<Uuid>,
    /// 1–10,000 students; omit for no limit.
    pub capacity: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SectionTeacher {
    pub assignment_id: Uuid,
    pub user_id: Uuid,
    #[schema(example = "teacher")]
    pub role: String,
    pub display_name: String,
    pub staff_id: Option<String>,
}

fn normalise_title(title: &str) -> Result<String, ApiError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    Ok(title.to_owned())
}

fn unique_or(err: sqlx::Error, conflict: &str) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict(conflict.to_owned())
        }
        _ => err.into(),
    }
}

fn in_use_or(err: sqlx::Error, conflict: &str) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            ApiError::Conflict(conflict.to_owned())
        }
        _ => err.into(),
    }
}

/// Where a program sits, for checks on it and roles scoped to it.
pub(crate) async fn program_resource(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Resource, ApiError> {
    let row: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT d.campus_id, p.department_id FROM programs p \
         LEFT JOIN departments d ON d.id = p.department_id WHERE p.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let (campus, department) = row.ok_or_else(|| ApiError::NotFound("No such program".into()))?;
    Ok(Resource {
        program: Some(id),
        ..Resource::unit(campus, department)
    })
}

/// Where a course sits; its offerings share this resource.
pub(crate) async fn course_resource(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Resource, ApiError> {
    let row: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT d.campus_id, c.department_id FROM courses c \
         LEFT JOIN departments d ON d.id = c.department_id WHERE c.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let (campus, department) = row.ok_or_else(|| ApiError::NotFound("No such course".into()))?;
    Ok(Resource {
        course: Some(id),
        ..Resource::unit(campus, department)
    })
}

/// Where a section sits: its own campus (or the department's), the course's
/// department, the course and the section.
pub(crate) async fn section_resource(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Resource, ApiError> {
    type Row = (Option<Uuid>, Option<Uuid>, Option<Uuid>, Uuid);
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.campus_id, d.campus_id, c.department_id, c.id FROM sections s \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         LEFT JOIN departments d ON d.id = c.department_id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let (campus, department_campus, department, course) =
        row.ok_or_else(|| ApiError::NotFound("No such section".into()))?;
    Ok(Resource {
        course: Some(course),
        section: Some(id),
        ..Resource::unit(campus.or(department_campus), department)
    })
}

/// A body's reference to something that doesn't exist is invalid input, not a
/// missing URL.
fn unprocessable_if_missing(err: ApiError) -> ApiError {
    match err {
        ApiError::NotFound(message) => ApiError::Unprocessable(message),
        other => other,
    }
}

/// Removes role assignments scoped to a deleted program, course or section.
pub(crate) async fn remove_scoped_roles(
    conn: &mut PgConnection,
    scope_type: &str,
    scope_id: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM role_assignments WHERE scope_type = $1 AND scope_id = $2")
        .bind(scope_type)
        .bind(scope_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- courses

/// Courses, ordered by code.
#[utoipa::path(
    get,
    path = "/v1/courses",
    tag = "academics",
    security(("bearer" = [])),
    params(CourseQuery),
    responses(
        (status = 200, description = "Courses", body = [Course]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_courses(
    access: Access,
    Query(query): Query<CourseQuery>,
) -> Result<Json<Vec<Course>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let courses = sqlx::query_as(course_select!(
        "WHERE $1::uuid IS NULL OR c.department_id = $1 ORDER BY c.code"
    ))
    .bind(query.department_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(courses))
}

const COURSE_CONFLICT: &str = "A course with this code already exists";
const PREREQUISITE_SELF: &str = "A course can't be its own prerequisite";
const PREREQUISITE_CYCLE: &str = "Course prerequisites can't form a cycle";

async fn has_prerequisite_cycle(
    conn: &mut sqlx::PgConnection,
    course_id: Uuid,
    prerequisite_course_id: Option<Uuid>,
) -> Result<bool, ApiError> {
    let Some(prerequisite_course_id) = prerequisite_course_id else {
        return Ok(false);
    };
    sqlx::query_scalar(
        "WITH RECURSIVE chain(id) AS ( \
             SELECT $1::uuid \
             UNION \
             SELECT c.prerequisite_course_id FROM courses c \
             JOIN chain ON c.id = chain.id \
             WHERE c.prerequisite_course_id IS NOT NULL \
         ) \
         SELECT EXISTS (SELECT 1 FROM chain WHERE id = $2)",
    )
    .bind(prerequisite_course_id)
    .bind(course_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(Into::into)
}

/// Maps a course insert/update failure: a duplicate code is a 409, a
/// dangling `prerequisite_course_id` (or `department_id`) is a 422.
fn course_save_error(err: sqlx::Error) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict(COURSE_CONFLICT.into())
        }
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            ApiError::Unprocessable("No such prerequisite course".into())
        }
        _ => err.into(),
    }
}

#[utoipa::path(
    post,
    path = "/v1/courses",
    tag = "academics",
    security(("bearer" = [])),
    request_body = CourseBody,
    responses(
        (status = 201, description = "Created", body = Course),
        (status = 403, description = "Missing academics.manage for the department", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails),
        (status = 422, description = "Invalid code, title, department or prerequisite", body = ProblemDetails)
    )
)]
async fn create_course(
    access: Access,
    Json(body): Json<CourseBody>,
) -> Result<(StatusCode, Json<Course>), ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = accounts::resolve_units(&mut tx, None, body.department_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;
    let id = new_id();
    let code = normalise_code(&body.code)?;
    let title = normalise_title(&body.title)?;
    let credit_hours = normalise_credit_hours(body.credit_hours)?;
    if has_prerequisite_cycle(&mut tx, id, body.prerequisite_course_id).await? {
        return Err(ApiError::Unprocessable(PREREQUISITE_CYCLE.into()));
    }
    sqlx::query(
        "INSERT INTO courses (id, department_id, code, title, credit_hours, prerequisite_course_id) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(body.department_id)
    .bind(&code)
    .bind(&title)
    .bind(credit_hours)
    .bind(body.prerequisite_course_id)
    .execute(&mut *tx)
    .await
    .map_err(course_save_error)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "course.created",
        "course",
        &id.to_string(),
        json!({ "code": code, "title": title, "department_id": body.department_id }),
    )
    .await?;
    let course = fetch_course(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(course)))
}

#[utoipa::path(
    patch,
    path = "/v1/courses/{id}",
    tag = "academics",
    security(("bearer" = [])),
    request_body = CourseBody,
    params(("id" = Uuid, Path, description = "Course id")),
    responses(
        (status = 200, description = "Updated", body = Course),
        (status = 403, description = "Missing academics.manage where the course is or moves to", body = ProblemDetails),
        (status = 404, description = "No such course", body = ProblemDetails),
        (status = 409, description = "Code already used", body = ProblemDetails),
        (status = 422, description = "Invalid code, title, department or prerequisite", body = ProblemDetails)
    )
)]
async fn update_course(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<CourseBody>,
) -> Result<Json<Course>, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = course_resource(&mut tx, id).await?;
    access.require(keys::ACADEMICS_MANAGE, &current)?;
    let moved_to = accounts::resolve_units(&mut tx, None, body.department_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &moved_to)?;
    let code = normalise_code(&body.code)?;
    let title = normalise_title(&body.title)?;
    let credit_hours = normalise_credit_hours(body.credit_hours)?;
    if body.prerequisite_course_id == Some(id) {
        return Err(ApiError::Unprocessable(PREREQUISITE_SELF.into()));
    }
    if has_prerequisite_cycle(&mut tx, id, body.prerequisite_course_id).await? {
        return Err(ApiError::Unprocessable(PREREQUISITE_CYCLE.into()));
    }
    sqlx::query(
        "UPDATE courses SET department_id = $2, code = $3, title = $4, credit_hours = $5, \
         prerequisite_course_id = $6, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(body.department_id)
    .bind(&code)
    .bind(&title)
    .bind(credit_hours)
    .bind(body.prerequisite_course_id)
    .execute(&mut *tx)
    .await
    .map_err(course_save_error)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "course.updated",
        "course",
        &id.to_string(),
        json!({ "code": code, "title": title, "department_id": body.department_id }),
    )
    .await?;
    let course = fetch_course(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(course))
}

#[utoipa::path(
    delete,
    path = "/v1/courses/{id}",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Course id")),
    responses(
        (status = 204, description = "Deleted, with its curriculum entries and course-scoped roles"),
        (status = 403, description = "Missing academics.manage", body = ProblemDetails),
        (status = 404, description = "No such course", body = ProblemDetails),
        (status = 409, description = "The course is offered in a term", body = ProblemDetails)
    )
)]
async fn delete_course(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = course_resource(&mut tx, id).await?;
    access.require(keys::ACADEMICS_MANAGE, &current)?;
    remove_scoped_roles(&mut tx, "course", id).await?;
    sqlx::query("DELETE FROM courses WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| in_use_or(err, "The course is offered in a term"))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "course.deleted",
        "course",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------- curriculum

/// A program's courses, by stage then code.
#[utoipa::path(
    get,
    path = "/v1/programs/{id}/courses",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Program id")),
    responses(
        (status = 200, description = "Curriculum", body = [CurriculumCourse]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such program", body = ProblemDetails)
    )
)]
async fn list_curriculum(
    access: Access,
    Path(program_id): Path<Uuid>,
) -> Result<Json<Vec<CurriculumCourse>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let mut conn = access.db().acquire().await?;
    program_resource(&mut conn, program_id).await?;
    let courses = sqlx::query_as(
        "SELECT c.id AS course_id, c.code, c.title, pc.stage, pc.required \
         FROM program_courses pc JOIN courses c ON c.id = pc.course_id \
         WHERE pc.program_id = $1 ORDER BY pc.stage NULLS LAST, c.code",
    )
    .bind(program_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(courses))
}

#[utoipa::path(
    put,
    path = "/v1/programs/{id}/courses/{course_id}",
    tag = "academics",
    security(("bearer" = [])),
    request_body = CurriculumBody,
    params(
        ("id" = Uuid, Path, description = "Program id"),
        ("course_id" = Uuid, Path, description = "Course id")
    ),
    responses(
        (status = 200, description = "Added or updated", body = CurriculumCourse),
        (status = 403, description = "Missing academics.manage for the program", body = ProblemDetails),
        (status = 404, description = "No such program or course", body = ProblemDetails),
        (status = 422, description = "Invalid stage", body = ProblemDetails)
    )
)]
async fn set_curriculum_course(
    access: Access,
    Path((program_id, course_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CurriculumBody>,
) -> Result<Json<CurriculumCourse>, ApiError> {
    if body.stage.is_some_and(|stage| !(1..=20).contains(&stage)) {
        return Err(ApiError::Unprocessable("Stages are 1–20".into()));
    }
    let required = body.required.unwrap_or(true);
    let mut tx = access.db().begin().await?;
    let program = program_resource(&mut tx, program_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &program)?;
    course_resource(&mut tx, course_id).await?;

    sqlx::query(
        "INSERT INTO program_courses (program_id, course_id, stage, required) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (program_id, course_id) DO UPDATE SET stage = $3, required = $4",
    )
    .bind(program_id)
    .bind(course_id)
    .bind(body.stage)
    .bind(required)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "program.course_set",
        "program",
        &program_id.to_string(),
        json!({ "course_id": course_id, "stage": body.stage, "required": required }),
    )
    .await?;
    let entry = sqlx::query_as(
        "SELECT c.id AS course_id, c.code, c.title, pc.stage, pc.required \
         FROM program_courses pc JOIN courses c ON c.id = pc.course_id \
         WHERE pc.program_id = $1 AND pc.course_id = $2",
    )
    .bind(program_id)
    .bind(course_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(entry))
}

#[utoipa::path(
    delete,
    path = "/v1/programs/{id}/courses/{course_id}",
    tag = "academics",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Program id"),
        ("course_id" = Uuid, Path, description = "Course id")
    ),
    responses(
        (status = 204, description = "Removed from the curriculum"),
        (status = 403, description = "Missing academics.manage for the program", body = ProblemDetails),
        (status = 404, description = "No such program, or the course isn't in its curriculum", body = ProblemDetails)
    )
)]
async fn remove_curriculum_course(
    access: Access,
    Path((program_id, course_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let program = program_resource(&mut tx, program_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &program)?;
    let removed =
        sqlx::query("DELETE FROM program_courses WHERE program_id = $1 AND course_id = $2")
            .bind(program_id)
            .bind(course_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    if removed == 0 {
        return Err(ApiError::NotFound(
            "The course isn't in this program's curriculum".into(),
        ));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "program.course_removed",
        "program",
        &program_id.to_string(),
        json!({ "course_id": course_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// -------------------------------------------------------------- offerings

/// `SELECT` for [`Offering`] followed by the given clause.
macro_rules! offering_select {
    ($rest:literal) => {
        concat!(
            "SELECT o.id, o.course_id, c.code AS course_code, \
     c.title AS course_title, c.department_id, o.term_id, t.name AS term_name, t.academic_year_id, \
     (SELECT count(*) FROM sections s WHERE s.offering_id = o.id) AS section_count \
     FROM course_offerings o \
     JOIN courses c ON c.id = o.course_id \
     JOIN terms t ON t.id = o.term_id ",
            $rest
        )
    };
}

/// Offerings, by term start then course code.
#[utoipa::path(
    get,
    path = "/v1/offerings",
    tag = "academics",
    security(("bearer" = [])),
    params(OfferingQuery),
    responses(
        (status = 200, description = "Course offerings", body = [Offering]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_offerings(
    access: Access,
    Query(query): Query<OfferingQuery>,
) -> Result<Json<Vec<Offering>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let offerings = sqlx::query_as(offering_select!(
        "WHERE ($1::uuid IS NULL OR o.term_id = $1) \
         AND ($2::uuid IS NULL OR o.course_id = $2) ORDER BY t.starts_on, c.code"
    ))
    .bind(query.term_id)
    .bind(query.course_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(offerings))
}

/// The offering's course id.
async fn offering_course(conn: &mut PgConnection, id: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT course_id FROM course_offerings WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such course offering".into()))
}

#[utoipa::path(
    post,
    path = "/v1/offerings",
    tag = "academics",
    security(("bearer" = [])),
    request_body = OfferingBody,
    responses(
        (status = 201, description = "Created", body = Offering),
        (status = 403, description = "Missing academics.manage for the course", body = ProblemDetails),
        (status = 409, description = "The course is already offered in the term", body = ProblemDetails),
        (status = 422, description = "No such course or term", body = ProblemDetails)
    )
)]
async fn create_offering(
    access: Access,
    Json(body): Json<OfferingBody>,
) -> Result<(StatusCode, Json<Offering>), ApiError> {
    let mut tx = access.db().begin().await?;
    let course = course_resource(&mut tx, body.course_id)
        .await
        .map_err(unprocessable_if_missing)?;
    access.require(keys::ACADEMICS_MANAGE, &course)?;
    let term_exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM terms WHERE id = $1)")
        .bind(body.term_id)
        .fetch_one(&mut *tx)
        .await?;
    if !term_exists {
        return Err(ApiError::Unprocessable("No such term".into()));
    }
    let id = new_id();
    sqlx::query("INSERT INTO course_offerings (id, course_id, term_id) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(body.course_id)
        .bind(body.term_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| unique_or(err, "The course is already offered in this term"))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "offering.created",
        "offering",
        &id.to_string(),
        json!({ "course_id": body.course_id, "term_id": body.term_id }),
    )
    .await?;
    let offering = sqlx::query_as(offering_select!("WHERE o.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(offering)))
}

#[utoipa::path(
    delete,
    path = "/v1/offerings/{id}",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Course offering id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage for the course", body = ProblemDetails),
        (status = 404, description = "No such course offering", body = ProblemDetails),
        (status = 409, description = "The offering still has sections", body = ProblemDetails)
    )
)]
async fn delete_offering(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let course_id = offering_course(&mut tx, id).await?;
    let course = course_resource(&mut tx, course_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &course)?;
    sqlx::query("DELETE FROM course_offerings WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| in_use_or(err, "Delete the offering's sections first"))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "offering.deleted",
        "offering",
        &id.to_string(),
        json!({ "course_id": course_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// --------------------------------------------------------------- sections

const SECTION_CONFLICT: &str = "The offering already has a section with this code";

fn check_capacity(capacity: Option<i32>) -> Result<(), ApiError> {
    if capacity.is_some_and(|capacity| !(1..=10_000).contains(&capacity)) {
        return Err(ApiError::Unprocessable(
            "Capacity must be 1–10,000 students".into(),
        ));
    }
    Ok(())
}

/// Checks the section's campus against the course's department and returns
/// where the section will sit.
async fn placed_section(
    conn: &mut PgConnection,
    course: &Resource,
    campus_id: Option<Uuid>,
) -> Result<Resource, ApiError> {
    let units = accounts::resolve_units(conn, campus_id, course.department)
        .await
        .map_err(|err| match err {
            ApiError::Unprocessable(message)
                if message == "The department belongs to another campus" =>
            {
                ApiError::Unprocessable("The course's department belongs to another campus".into())
            }
            other => other,
        })?;
    Ok(Resource {
        course: course.course,
        ..units
    })
}

/// Sections of an offering, by code.
#[utoipa::path(
    get,
    path = "/v1/offerings/{id}/sections",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Course offering id")),
    responses(
        (status = 200, description = "Sections", body = [Section]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such course offering", body = ProblemDetails)
    )
)]
async fn list_sections(
    access: Access,
    Path(offering_id): Path<Uuid>,
) -> Result<Json<Vec<Section>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let mut conn = access.db().acquire().await?;
    offering_course(&mut conn, offering_id).await?;
    let sections = sqlx::query_as(
        "SELECT id, offering_id, code, campus_id, capacity FROM sections \
         WHERE offering_id = $1 ORDER BY code",
    )
    .bind(offering_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(sections))
}

#[utoipa::path(
    post,
    path = "/v1/offerings/{id}/sections",
    tag = "academics",
    security(("bearer" = [])),
    request_body = SectionBody,
    params(("id" = Uuid, Path, description = "Course offering id")),
    responses(
        (status = 201, description = "Created", body = Section),
        (status = 403, description = "Missing academics.manage for the course and campus", body = ProblemDetails),
        (status = 404, description = "No such course offering", body = ProblemDetails),
        (status = 409, description = "Code already used in the offering", body = ProblemDetails),
        (status = 422, description = "Invalid code, campus or capacity", body = ProblemDetails)
    )
)]
async fn create_section(
    access: Access,
    Path(offering_id): Path<Uuid>,
    Json(body): Json<SectionBody>,
) -> Result<(StatusCode, Json<Section>), ApiError> {
    let code = normalise_code(&body.code)?;
    check_capacity(body.capacity)?;
    let mut tx = access.db().begin().await?;
    let course_id = offering_course(&mut tx, offering_id).await?;
    let course = course_resource(&mut tx, course_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &course)?;
    let placed = placed_section(&mut tx, &course, body.campus_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &placed)?;

    let section = Section {
        id: new_id(),
        offering_id,
        code,
        campus_id: body.campus_id,
        capacity: body.capacity,
    };
    sqlx::query(
        "INSERT INTO sections (id, offering_id, code, campus_id, capacity) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(section.id)
    .bind(offering_id)
    .bind(&section.code)
    .bind(section.campus_id)
    .bind(section.capacity)
    .execute(&mut *tx)
    .await
    .map_err(|err| unique_or(err, SECTION_CONFLICT))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "section.created",
        "section",
        &section.id.to_string(),
        json!({
            "offering_id": offering_id,
            "code": section.code,
            "campus_id": section.campus_id,
            "capacity": section.capacity,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(section)))
}

#[utoipa::path(
    patch,
    path = "/v1/sections/{id}",
    tag = "academics",
    security(("bearer" = [])),
    request_body = SectionBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Updated", body = Section),
        (status = 403, description = "Missing academics.manage where the section is or moves to", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Code already used in the offering", body = ProblemDetails),
        (status = 422, description = "Invalid code, campus or capacity", body = ProblemDetails)
    )
)]
async fn update_section(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<SectionBody>,
) -> Result<Json<Section>, ApiError> {
    let code = normalise_code(&body.code)?;
    check_capacity(body.capacity)?;
    let mut tx = access.db().begin().await?;
    let current = section_resource(&mut tx, id).await?;
    access.require(keys::ACADEMICS_MANAGE, &current)?;
    let placed = placed_section(&mut tx, &current, body.campus_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &placed)?;

    let section: Section = sqlx::query_as(
        "UPDATE sections SET code = $2, campus_id = $3, capacity = $4, updated_at = now() \
         WHERE id = $1 RETURNING id, offering_id, code, campus_id, capacity",
    )
    .bind(id)
    .bind(&code)
    .bind(body.campus_id)
    .bind(body.capacity)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| unique_or(err, SECTION_CONFLICT))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "section.updated",
        "section",
        &id.to_string(),
        json!({ "code": section.code, "campus_id": section.campus_id, "capacity": section.capacity }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(section))
}

#[utoipa::path(
    delete,
    path = "/v1/sections/{id}",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 204, description = "Deleted, with the roles, timetable and content scoped to it"),
        (status = 403, description = "Missing academics.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Students are still enrolled in the section", body = ProblemDetails)
    )
)]
async fn delete_section(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = section_resource(&mut tx, id).await?;
    access.require(keys::ACADEMICS_MANAGE, &current)?;
    remove_scoped_roles(&mut tx, "section", id).await?;
    sqlx::query("DELETE FROM sections WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| in_use_or(err, "Unenrol its students first"))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "section.deleted",
        "section",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// People holding a role scoped to the section (teachers, assistants), by name.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/teachers",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Section staff", body = [SectionTeacher]),
        (status = 403, description = "Missing org.structure.view for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_section_teachers(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<SectionTeacher>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, id).await?;
    access.require(keys::ORG_STRUCTURE_VIEW, &resource)?;
    let teachers = sqlx::query_as(
        "SELECT ra.id AS assignment_id, u.id AS user_id, ra.role, u.display_name, s.staff_id \
         FROM role_assignments ra \
         JOIN users u ON u.id = ra.user_id \
         LEFT JOIN staff s ON s.user_id = u.id \
         WHERE ra.scope_type = 'section' AND ra.scope_id = $1 \
         ORDER BY u.display_name, ra.role",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(teachers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_capacities_are_checked() {
        assert_eq!(normalise_title("  Algebra I ").expect("valid"), "Algebra I");
        assert!(normalise_title("").is_err());
        assert!(normalise_title(&"x".repeat(201)).is_err());
        assert!(check_capacity(None).is_ok());
        assert!(check_capacity(Some(40)).is_ok());
        assert!(check_capacity(Some(0)).is_err());
        assert!(check_capacity(Some(10_001)).is_err());
    }
}
