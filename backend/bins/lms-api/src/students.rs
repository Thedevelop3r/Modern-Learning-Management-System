//! Admissions (PLAN.md §6): student accounts from the student template,
//! program placement, and guardians (§7.1).
//!
//! Students under the organisation's age of majority are admitted only with
//! a guardian whose consent the school has recorded, and keep at least one
//! such guardian. Guardians see only the students linked to them.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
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
use crate::accounts::{self, Mode, Overrides, Person, Subject, Templates};
use crate::assignments::{self, ValidAssignment};
use crate::audit;
use crate::authz::Access;
use crate::credentials::{self, Occasion, SendCredentialsQuery};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_students, admit_student))
        .routes(routes!(export_students))
        .routes(routes!(get_student, update_student))
        .routes(routes!(link_guardian))
        .routes(routes!(unlink_guardian))
        .routes(routes!(find_guardians))
        .routes(routes!(my_students))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct Student {
    pub user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub username: Option<String>,
    pub email: Option<String>,
    pub display_name: String,
    pub first_name: String,
    pub last_name: String,
    /// `YYYY-MM-DD`.
    pub date_of_birth: Option<String>,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    pub program_id: Option<Uuid>,
    /// Where the student currently stands in their program's level sequence
    /// (`promotion.rs`, PLAN.md §6); `null` if the program has no levels
    /// configured or the student isn't placed at one yet.
    pub current_level_id: Option<Uuid>,
    /// Standing with the institution: `active`, `graduated` or `withdrawn`.
    pub status: String,
    /// The account: `active` or `suspended`.
    pub account_status: String,
    pub must_change_password: bool,
    /// `YYYY-MM-DD`.
    pub admitted_on: String,
    /// Under the organisation's age of majority today.
    pub minor: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct Guardian {
    pub user_id: Uuid,
    #[schema(example = "G2600042")]
    pub guardian_id: String,
    pub username: Option<String>,
    pub email: Option<String>,
    pub display_name: String,
    pub first_name: String,
    pub last_name: String,
    #[schema(example = "+923001234567")]
    pub phone: Option<String>,
    /// The account: `active` or `suspended`.
    pub account_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct GuardianLink {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub guardian: Guardian,
    #[schema(example = "mother")]
    pub relationship: String,
    /// RFC 3339 timestamp of when the school recorded consent.
    pub consent_recorded_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StudentDetail {
    #[serde(flatten)]
    pub student: Student,
    pub guardians: Vec<GuardianLink>,
}

/// `SELECT` for [`Student`] followed by the given clause.
macro_rules! student_select {
    ($rest:literal) => {
        concat!(
            "SELECT st.user_id, st.student_id, u.username, u.email, u.display_name, \
             st.first_name, st.last_name, to_char(st.date_of_birth, 'YYYY-MM-DD') AS date_of_birth, \
             st.campus_id, st.department_id, st.program_id, st.current_level_id, st.status, \
             u.status AS account_status, u.must_change_password, \
             to_char(st.admitted_on, 'YYYY-MM-DD') AS admitted_on, \
             COALESCE(st.date_of_birth > (current_date - make_interval(years => p.age_of_majority))::date, false) AS minor \
             FROM students st JOIN users u ON u.id = st.user_id \
             CROSS JOIN organization_profile p ",
            $rest
        )
    };
}

/// `SELECT` for [`Guardian`] followed by the given clause.
macro_rules! guardian_select {
    ($rest:literal) => {
        concat!(
            "SELECT g.user_id, g.guardian_id, u.username, u.email, u.display_name, \
             g.first_name, g.last_name, g.phone, u.status AS account_status \
             FROM guardians g JOIN users u ON u.id = g.user_id ",
            $rest
        )
    };
}

/// `SELECT` for [`GuardianLink`] followed by the given clause.
macro_rules! guardian_link_select {
    ($rest:literal) => {
        concat!(
            "SELECT g.user_id, g.guardian_id, u.username, u.email, u.display_name, \
             g.first_name, g.last_name, g.phone, u.status AS account_status, sg.relationship, \
             to_json(sg.consent_recorded_at) #>> '{}' AS consent_recorded_at \
             FROM student_guardians sg JOIN guardians g ON g.user_id = sg.guardian_user_id \
             JOIN users u ON u.id = g.user_id ",
            $rest
        )
    };
}

pub(crate) fn student_resource(student: &Student) -> Resource {
    Resource::unit(student.campus_id, student.department_id)
}

pub(crate) fn can_view(access: &Access, resource: &Resource) -> bool {
    access.allows(keys::USER_VIEW, resource) || access.allows(keys::STUDENT_ADMIT, resource)
}

/// Whether `guardian_user_id` is a recorded guardian of `student_user_id` —
/// the guardian portal's own access check (PLAN.md §6), independent of
/// RBAC: a guardian has no role assignments or permissions of their own,
/// only this relationship, so every guardian-facing endpoint across this
/// crate (`attendance.rs`, `calculation.rs`, `announcements.rs`,
/// `finance.rs`, `report_cards.rs`) calls this instead of `can_view`.
pub(crate) async fn guardian_can_view(
    conn: &mut PgConnection,
    guardian_user_id: Uuid,
    student_user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM student_guardians \
         WHERE guardian_user_id = $1 AND student_user_id = $2)",
    )
    .bind(guardian_user_id)
    .bind(student_user_id)
    .fetch_one(&mut *conn)
    .await?)
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn display_name(first_name: &str, last_name: &str) -> String {
    format!("{first_name} {last_name}").trim().to_owned()
}

pub(crate) async fn fetch_student(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Student, ApiError> {
    sqlx::query_as(student_select!("WHERE st.user_id = $1"))
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such student".into()))
}

async fn fetch_detail(conn: &mut PgConnection, user_id: Uuid) -> Result<StudentDetail, ApiError> {
    let student = fetch_student(&mut *conn, user_id).await?;
    let guardians = sqlx::query_as(guardian_link_select!(
        "WHERE sg.student_user_id = $1 ORDER BY sg.created_at, g.guardian_id"
    ))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(StudentDetail { student, guardians })
}

/// Placement from a program, department and campus, which must agree. The
/// program's department (and that department's campus) fill in omitted ones.
pub(crate) async fn resolve_placement(
    conn: &mut PgConnection,
    campus_id: Option<Uuid>,
    department_id: Option<Uuid>,
    program_id: Option<Uuid>,
) -> Result<Resource, ApiError> {
    let mut department_id = department_id;
    if let Some(program) = program_id {
        let program_department: Option<Option<Uuid>> =
            sqlx::query_scalar("SELECT department_id FROM programs WHERE id = $1")
                .bind(program)
                .fetch_optional(&mut *conn)
                .await?;
        let Some(program_department) = program_department else {
            return Err(ApiError::Unprocessable("No such program".into()));
        };
        match (department_id, program_department) {
            (Some(given), Some(offered_by)) if given != offered_by => {
                return Err(ApiError::Unprocessable(
                    "The program belongs to another department".into(),
                ));
            }
            (None, Some(offered_by)) => department_id = Some(offered_by),
            _ => {}
        }
    }
    accounts::resolve_units(conn, campus_id, department_id).await
}

/// Rejects future dates; returns whether the student is a minor today and
/// the organisation's age of majority.
async fn check_birth_date(
    conn: &mut PgConnection,
    date_of_birth: Option<&str>,
) -> Result<(bool, i16), ApiError> {
    let (future, minor, age_of_majority): (bool, bool, i16) = sqlx::query_as(
        "SELECT COALESCE($1::date > current_date, false), \
                COALESCE($1::date > (current_date - make_interval(years => age_of_majority))::date, false), \
                age_of_majority \
         FROM organization_profile",
    )
    .bind(date_of_birth)
    .fetch_one(&mut *conn)
    .await?;
    if future {
        return Err(ApiError::Unprocessable(
            "The date of birth is in the future".into(),
        ));
    }
    Ok((minor, age_of_majority))
}

fn minor_needs_guardian(age_of_majority: i16) -> String {
    format!("Students under {age_of_majority} need a guardian whose consent is recorded")
}

async fn has_consented_guardian(conn: &mut PgConnection, student: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM student_guardians \
         WHERE student_user_id = $1 AND consent_recorded_at IS NOT NULL)",
    )
    .bind(student)
    .fetch_one(&mut *conn)
    .await?)
}

fn normalise_birth_date(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(date) = value.map(str::trim).filter(|date| !date.is_empty()) else {
        return Ok(None);
    };
    if is_calendar_date(date) {
        Ok(Some(date.to_owned()))
    } else {
        Err(ApiError::Unprocessable(
            "Dates of birth use YYYY-MM-DD".into(),
        ))
    }
}

/// `YYYY-MM-DD` naming a real day from 1900 on.
pub(crate) fn is_calendar_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let number = |range: std::ops::Range<usize>| {
        value
            .get(range)
            .filter(|part| part.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|part| part.parse::<u32>().ok())
    };
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    year >= 1900 && (1..=days).contains(&day)
}

/// Digits with an optional leading `+`; spaces, brackets, dots and hyphens
/// are removed so the same number always matches.
pub(crate) fn normalise_phone(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(phone) = value.map(str::trim).filter(|phone| !phone.is_empty()) else {
        return Ok(None);
    };
    let (plus, rest) = match phone.strip_prefix('+') {
        Some(rest) => (true, rest),
        None => (false, phone),
    };
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
    let formatting_only = rest
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '(' | ')' | '-' | '.'));
    if !formatting_only || !(6..=15).contains(&digits.len()) {
        return Err(ApiError::Unprocessable(
            "Phone numbers use 6–15 digits, optionally starting with +".into(),
        ));
    }
    Ok(Some(if plus { format!("+{digits}") } else { digits }))
}

fn normalise_relationship(value: &str) -> Result<String, ApiError> {
    let relationship = value.trim().to_lowercase();
    if relationship.is_empty() || relationship.chars().count() > 50 {
        return Err(ApiError::Unprocessable(
            "Relationships must be 1–50 characters".into(),
        ));
    }
    Ok(relationship)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GuardianInput {
    /// An existing guardian, e.g. a sibling's parent. Omit to create one.
    pub guardian_user_id: Option<Uuid>,
    /// Required for a new guardian.
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub email: Option<String>,
    #[schema(example = "+92 300 1234567")]
    pub phone: Option<String>,
    /// Overrides the generated username of a new guardian.
    pub username: Option<String>,
    #[schema(example = "mother")]
    pub relationship: String,
    /// The school holds this guardian's consent for the student.
    #[serde(default)]
    pub consent_recorded: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NewGuardianCredentials {
    pub user_id: Uuid,
    pub username: String,
    /// Shown only in this response.
    pub temporary_password: String,
    /// The sign-in details were emailed to the guardian.
    pub credentials_sent: bool,
}

/// A temporary password and its hash for each guardian that will be created.
pub(crate) async fn guardian_passwords(
    inputs: &[GuardianInput],
) -> Result<Vec<Option<(String, String)>>, ApiError> {
    let mut passwords = Vec::with_capacity(inputs.len());
    for input in inputs {
        passwords.push(match input.guardian_user_id {
            Some(_) => None,
            None => {
                let password = accounts::temporary_password();
                let hash = accounts::hash_password(password.clone()).await?;
                Some((password, hash))
            }
        });
    }
    Ok(passwords)
}

/// Links a guardian to a student, creating the guardian's account when no
/// existing guardian is given. Returns the guardian's user id and, for a new
/// account, its credentials.
async fn add_guardian(
    access: &Access,
    conn: &mut PgConnection,
    student: Uuid,
    input: &GuardianInput,
    password: Option<(String, String)>,
) -> Result<(Uuid, Option<NewGuardianCredentials>), ApiError> {
    let relationship = normalise_relationship(&input.relationship)?;
    let (guardian, credentials) = match (input.guardian_user_id, password) {
        (Some(guardian), _) => {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM guardians WHERE user_id = $1)")
                    .bind(guardian)
                    .fetch_one(&mut *conn)
                    .await?;
            if !exists {
                return Err(ApiError::Unprocessable("No such guardian".into()));
            }
            (guardian, None)
        }
        (None, Some((temporary_password, password_hash))) => {
            let (user_id, username) =
                create_guardian(access, &mut *conn, input, password_hash).await?;
            let credentials = NewGuardianCredentials {
                user_id,
                username,
                temporary_password,
                credentials_sent: false,
            };
            (user_id, Some(credentials))
        }
        (None, None) => {
            return Err(ApiError::Internal(anyhow::anyhow!(
                "no password prepared for a new guardian"
            )));
        }
    };

    sqlx::query(
        "INSERT INTO student_guardians \
         (student_user_id, guardian_user_id, relationship, consent_recorded_at, consent_recorded_by) \
         VALUES ($1, $2, $3, CASE WHEN $4 THEN now() END, CASE WHEN $4 THEN $5::uuid END)",
    )
    .bind(student)
    .bind(guardian)
    .bind(&relationship)
    .bind(input.consent_recorded)
    .bind(access.user_id())
    .execute(&mut *conn)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("This guardian is already linked to the student".into())
        }
        _ => err.into(),
    })?;
    audit::record(
        &mut *conn,
        access.user_id(),
        "guardian.linked",
        "user",
        &student.to_string(),
        json!({
            "guardian_user_id": guardian,
            "relationship": relationship,
            "consent_recorded": input.consent_recorded,
        }),
    )
    .await?;
    Ok((guardian, credentials))
}

async fn create_guardian(
    access: &Access,
    conn: &mut PgConnection,
    input: &GuardianInput,
    password_hash: String,
) -> Result<(Uuid, String), ApiError> {
    let (first_name, last_name) = accounts::normalise_names(
        input.first_name.as_deref().unwrap_or_default(),
        input.last_name.as_deref().unwrap_or_default(),
    )?;
    let phone = normalise_phone(input.phone.as_deref())?;
    let templates = accounts::load_patterns(&mut *conn, Subject::Guardian)
        .await?
        .parse()?;
    let generated = accounts::generate(
        &mut *conn,
        Subject::Guardian,
        &templates,
        &Person {
            first_name: &first_name,
            last_name: &last_name,
            campus_id: None,
            department_id: None,
            program_id: None,
        },
        &Overrides {
            username: input.username.as_deref(),
            email: input.email.as_deref(),
        },
        Mode::Allocate,
    )
    .await?;

    let user_id = new_id();
    sqlx::query(
        "INSERT INTO users (id, email, display_name, password_hash, username, must_change_password) \
         VALUES ($1, $2, $3, $4, $5, true)",
    )
    .bind(user_id)
    .bind(&generated.email)
    .bind(display_name(&first_name, &last_name))
    .bind(password_hash)
    .bind(&generated.username)
    .execute(&mut *conn)
    .await
    .map_err(accounts::account_conflict)?;
    sqlx::query(
        "INSERT INTO guardians (user_id, guardian_id, first_name, last_name, phone) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(user_id)
    .bind(&generated.id)
    .bind(&first_name)
    .bind(&last_name)
    .bind(&phone)
    .execute(&mut *conn)
    .await
    .map_err(accounts::account_conflict)?;
    assignments::insert(&mut *conn, user_id, &ValidAssignment::system("guardian")).await?;
    audit::record(
        &mut *conn,
        access.user_id(),
        "guardian.created",
        "user",
        &user_id.to_string(),
        json!({
            "guardian_id": generated.id,
            "username": generated.username,
            "email": generated.email,
        }),
    )
    .await?;
    Ok((user_id, generated.username))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct StudentQuery {
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    pub program_id: Option<Uuid>,
    /// `active`, `graduated` or `withdrawn`.
    pub status: Option<String>,
    /// Maximum rows to return (default 50, max 200).
    pub limit: Option<i64>,
    /// Row offset for pagination (default 0).
    pub offset: Option<i64>,
}

/// Students the caller may view, ordered by student ID.
#[utoipa::path(
    get,
    path = "/v1/students",
    tag = "admissions",
    security(("bearer" = [])),
    params(StudentQuery),
    responses(
        (status = 200, description = "Students (total matching count in X-Total-Count header)", body = [Student]),
        (status = 403, description = "Missing user.view or student.admit", body = ProblemDetails)
    )
)]
async fn list_students(
    access: Access,
    Query(query): Query<StudentQuery>,
) -> Result<(axum::http::HeaderMap, Json<Vec<Student>>), ApiError> {
    if !mlms_rbac::holds_anywhere(&access.grants, keys::USER_VIEW) {
        access.require_anywhere(keys::STUDENT_ADMIT)?;
    }
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM students st \
         WHERE ($1::uuid IS NULL OR st.campus_id = $1) \
           AND ($2::uuid IS NULL OR st.department_id = $2) \
           AND ($3::uuid IS NULL OR st.program_id = $3) \
           AND ($4::text IS NULL OR st.status = $4)",
    )
    .bind(query.campus_id)
    .bind(query.department_id)
    .bind(query.program_id)
    .bind(&query.status)
    .fetch_one(access.db())
    .await?;

    let students: Vec<Student> = sqlx::query_as(student_select!(
        "WHERE ($1::uuid IS NULL OR st.campus_id = $1) \
           AND ($2::uuid IS NULL OR st.department_id = $2) \
           AND ($3::uuid IS NULL OR st.program_id = $3) \
           AND ($4::text IS NULL OR st.status = $4) \
         ORDER BY st.student_id \
         LIMIT $5 OFFSET $6"
    ))
    .bind(query.campus_id)
    .bind(query.department_id)
    .bind(query.program_id)
    .bind(&query.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(access.db())
    .await?;

    let visible: Vec<Student> = students
        .into_iter()
        .filter(|student| can_view(&access, &student_resource(student)))
        .collect();

    let mut headers = axum::http::HeaderMap::new();
    if let Ok(val) = axum::http::HeaderValue::from_str(&total.to_string()) {
        headers.insert(axum::http::HeaderName::from_static("x-total-count"), val);
    }
    headers.insert(
        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
        axum::http::HeaderValue::from_static("X-Total-Count"),
    );

    Ok((headers, Json(visible)))
}

/// Formats a single RFC 4180 CSV field.
pub(crate) fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

/// Exports visible students matching the query filters as CSV.
#[utoipa::path(
    get,
    path = "/v1/students/export",
    tag = "admissions",
    security(("bearer" = [])),
    params(StudentQuery),
    responses(
        (status = 200, description = "CSV file of matching students", body = String, content_type = "text/csv"),
        (status = 403, description = "Missing user.view or student.admit", body = ProblemDetails)
    )
)]
async fn export_students(
    access: Access,
    Query(query): Query<StudentQuery>,
) -> Result<Response, ApiError> {
    if !mlms_rbac::holds_anywhere(&access.grants, keys::USER_VIEW) {
        access.require_anywhere(keys::STUDENT_ADMIT)?;
    }
    let students: Vec<Student> = sqlx::query_as(student_select!(
        "WHERE ($1::uuid IS NULL OR st.campus_id = $1) \
           AND ($2::uuid IS NULL OR st.department_id = $2) \
           AND ($3::uuid IS NULL OR st.program_id = $3) \
           AND ($4::text IS NULL OR st.status = $4) \
         ORDER BY st.student_id"
    ))
    .bind(query.campus_id)
    .bind(query.department_id)
    .bind(query.program_id)
    .bind(&query.status)
    .fetch_all(access.db())
    .await?;

    let mut csv = String::from(
        "student_id,first_name,last_name,username,email,date_of_birth,status,account_status,admitted_on\r\n",
    );
    for student in students
        .into_iter()
        .filter(|student| can_view(&access, &student_resource(student)))
    {
        let fields = [
            csv_cell(&student.student_id),
            csv_cell(&student.first_name),
            csv_cell(&student.last_name),
            csv_cell(student.username.as_deref().unwrap_or("")),
            csv_cell(student.email.as_deref().unwrap_or("")),
            csv_cell(student.date_of_birth.as_deref().unwrap_or("")),
            csv_cell(&student.status),
            csv_cell(&student.account_status),
            csv_cell(&student.admitted_on),
        ];
        csv.push_str(&fields.join(","));
        csv.push_str("\r\n");
    }

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"students.csv\"".to_owned(),
            ),
        ],
        csv,
    )
        .into_response())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AdmitStudentBody {
    #[schema(example = "Zoya")]
    pub first_name: String,
    #[serde(default)]
    #[schema(example = "Khan")]
    pub last_name: String,
    /// `YYYY-MM-DD`. Minors need a guardian whose consent is recorded.
    #[schema(example = "2016-05-20")]
    pub date_of_birth: Option<String>,
    pub campus_id: Option<Uuid>,
    /// Taken from the program when omitted.
    pub department_id: Option<Uuid>,
    pub program_id: Option<Uuid>,
    /// Overrides the generated username.
    pub username: Option<String>,
    /// Optional; the student template may generate one.
    pub email: Option<String>,
    #[serde(default)]
    pub guardians: Vec<GuardianInput>,
    /// Email sign-in details to the student and new guardians that have an address.
    #[serde(default)]
    pub send_credentials: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AdmittedStudent {
    pub student: StudentDetail,
    /// Shown only in this response; the student must replace it at first login.
    pub temporary_password: String,
    /// The sign-in details were emailed to the student.
    pub credentials_sent: bool,
    /// Guardian accounts created by this admission.
    pub new_guardians: Vec<NewGuardianCredentials>,
}

/// Admits a student: account from the student template, placement and guardians.
#[utoipa::path(
    post,
    path = "/v1/students",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = AdmitStudentBody,
    responses(
        (status = 201, description = "Admitted", body = AdmittedStudent),
        (status = 403, description = "Missing student.admit there", body = ProblemDetails),
        (status = 409, description = "Username, email or guardian link already used", body = ProblemDetails),
        (status = 422, description = "Invalid input, a minor without a consented guardian, or a value the template needs is missing", body = ProblemDetails)
    )
)]
async fn admit_student(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<AdmitStudentBody>,
) -> Result<(StatusCode, Json<AdmittedStudent>), ApiError> {
    let temporary_password = accounts::temporary_password();
    let password_hash = accounts::hash_password(temporary_password.clone()).await?;
    let passwords = guardian_passwords(&body.guardians).await?;

    let mut tx = access.db().begin().await?;
    let templates = accounts::load_patterns(&mut tx, Subject::Student)
        .await?
        .parse()?;
    let input = NewStudent {
        first_name: &body.first_name,
        last_name: &body.last_name,
        date_of_birth: body.date_of_birth.as_deref(),
        campus_id: body.campus_id,
        department_id: body.department_id,
        program_id: body.program_id,
        username: body.username.as_deref(),
        email: body.email.as_deref(),
        guardians: &body.guardians,
    };
    let admission = insert_student(
        &access,
        &mut tx,
        &templates,
        &input,
        password_hash,
        passwords,
    )
    .await?;
    tx.commit().await?;
    let mut new_guardians = admission.new_guardians;
    let mut credentials_sent = false;
    if body.send_credentials {
        let tenant = &access.user.tenant;
        credentials_sent = credentials::send_to_user(
            &state,
            tenant,
            admission.student.student.user_id,
            &temporary_password,
            Occasion::NewAccount,
        )
        .await?;
        for guardian in &mut new_guardians {
            guardian.credentials_sent = credentials::send_to_user(
                &state,
                tenant,
                guardian.user_id,
                &guardian.temporary_password,
                Occasion::NewAccount,
            )
            .await?;
        }
    }
    Ok((
        StatusCode::CREATED,
        Json(AdmittedStudent {
            student: admission.student,
            temporary_password,
            credentials_sent,
            new_guardians,
        }),
    ))
}

/// A student to admit, from the API or a CSV row.
pub(crate) struct NewStudent<'a> {
    pub first_name: &'a str,
    pub last_name: &'a str,
    pub date_of_birth: Option<&'a str>,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    pub program_id: Option<Uuid>,
    pub username: Option<&'a str>,
    pub email: Option<&'a str>,
    pub guardians: &'a [GuardianInput],
}

pub(crate) struct Admission {
    pub student: StudentDetail,
    pub new_guardians: Vec<NewGuardianCredentials>,
}

/// Validates the input, checks the caller may admit there, applies the
/// minors rule, generates the student's identifiers and inserts the student
/// with their guardians, all inside `conn`'s transaction.
/// `guardian_passwords` pairs with `input.guardians`: a password and hash for
/// each guardian to create, `None` for existing ones.
pub(crate) async fn insert_student(
    access: &Access,
    conn: &mut PgConnection,
    templates: &Templates,
    input: &NewStudent<'_>,
    password_hash: String,
    guardian_passwords: Vec<Option<(String, String)>>,
) -> Result<Admission, ApiError> {
    let (first_name, last_name) = accounts::normalise_names(input.first_name, input.last_name)?;
    let date_of_birth = normalise_birth_date(input.date_of_birth)?;
    let placement = resolve_placement(
        &mut *conn,
        input.campus_id,
        input.department_id,
        input.program_id,
    )
    .await?;
    access.require(keys::STUDENT_ADMIT, &placement)?;
    let (minor, age_of_majority) = check_birth_date(&mut *conn, date_of_birth.as_deref()).await?;
    if minor
        && !input
            .guardians
            .iter()
            .any(|guardian| guardian.consent_recorded)
    {
        return Err(ApiError::Unprocessable(minor_needs_guardian(
            age_of_majority,
        )));
    }

    let generated = accounts::generate(
        &mut *conn,
        Subject::Student,
        templates,
        &Person {
            first_name: &first_name,
            last_name: &last_name,
            campus_id: placement.campus,
            department_id: placement.department,
            program_id: input.program_id,
        },
        &Overrides {
            username: input.username,
            email: input.email,
        },
        Mode::Allocate,
    )
    .await?;

    let user_id = new_id();
    sqlx::query(
        "INSERT INTO users (id, email, display_name, password_hash, username, must_change_password) \
         VALUES ($1, $2, $3, $4, $5, true)",
    )
    .bind(user_id)
    .bind(&generated.email)
    .bind(display_name(&first_name, &last_name))
    .bind(password_hash)
    .bind(&generated.username)
    .execute(&mut *conn)
    .await
    .map_err(accounts::account_conflict)?;
    sqlx::query(
        "INSERT INTO students \
         (user_id, student_id, first_name, last_name, date_of_birth, campus_id, department_id, program_id) \
         VALUES ($1, $2, $3, $4, $5::date, $6, $7, $8)",
    )
    .bind(user_id)
    .bind(&generated.id)
    .bind(&first_name)
    .bind(&last_name)
    .bind(&date_of_birth)
    .bind(placement.campus)
    .bind(placement.department)
    .bind(input.program_id)
    .execute(&mut *conn)
    .await
    .map_err(accounts::account_conflict)?;
    assignments::insert(&mut *conn, user_id, &ValidAssignment::system("student")).await?;

    let mut new_guardians = Vec::new();
    let mut guardian_ids = Vec::new();
    for (guardian, password) in input.guardians.iter().zip(guardian_passwords) {
        let (guardian_id, credentials) =
            add_guardian(access, &mut *conn, user_id, guardian, password).await?;
        guardian_ids.push(guardian_id);
        new_guardians.extend(credentials);
    }
    audit::record(
        &mut *conn,
        access.user_id(),
        "student.admitted",
        "user",
        &user_id.to_string(),
        json!({
            "student_id": generated.id,
            "username": generated.username,
            "program_id": input.program_id,
            "guardians": guardian_ids,
        }),
    )
    .await?;
    let student = fetch_detail(&mut *conn, user_id).await?;
    Ok(Admission {
        student,
        new_guardians,
    })
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 200, description = "Student with guardians", body = StudentDetail),
        (status = 403, description = "Missing user.view or student.admit there", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn get_student(
    access: Access,
    Path(user_id): Path<Uuid>,
) -> Result<Json<StudentDetail>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let detail = fetch_detail(&mut conn, user_id).await?;
    if !can_view(&access, &student_resource(&detail.student)) {
        return Err(forbidden());
    }
    Ok(Json(detail))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateStudentBody {
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    /// `YYYY-MM-DD`.
    pub date_of_birth: Option<String>,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    pub program_id: Option<Uuid>,
    /// `active`, `graduated` or `withdrawn`.
    #[schema(example = "active")]
    pub status: String,
}

/// Updates names, date of birth, placement and standing. Student IDs and
/// usernames don't change.
#[utoipa::path(
    patch,
    path = "/v1/students/{id}",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = UpdateStudentBody,
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 200, description = "Updated", body = StudentDetail),
        (status = 403, description = "Missing student.admit where the student is or moves to", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails),
        (status = 422, description = "Invalid input, or a minor without a consented guardian", body = ProblemDetails)
    )
)]
async fn update_student(
    access: Access,
    Path(user_id): Path<Uuid>,
    Json(body): Json<UpdateStudentBody>,
) -> Result<Json<StudentDetail>, ApiError> {
    let (first_name, last_name) = accounts::normalise_names(&body.first_name, &body.last_name)?;
    let date_of_birth = normalise_birth_date(body.date_of_birth.as_deref())?;
    if !matches!(body.status.as_str(), "active" | "graduated" | "withdrawn") {
        return Err(ApiError::Unprocessable(
            "status must be active, graduated or withdrawn".into(),
        ));
    }

    let mut tx = access.db().begin().await?;
    let current = fetch_student(&mut tx, user_id).await?;
    access.require(keys::STUDENT_ADMIT, &student_resource(&current))?;
    let placement =
        resolve_placement(&mut tx, body.campus_id, body.department_id, body.program_id).await?;
    access.require(keys::STUDENT_ADMIT, &placement)?;
    let (minor, age_of_majority) = check_birth_date(&mut tx, date_of_birth.as_deref()).await?;
    if minor && !has_consented_guardian(&mut tx, user_id).await? {
        return Err(ApiError::Unprocessable(minor_needs_guardian(
            age_of_majority,
        )));
    }

    sqlx::query(
        "UPDATE students SET first_name = $2, last_name = $3, date_of_birth = $4::date, \
         campus_id = $5, department_id = $6, program_id = $7, status = $8, updated_at = now() \
         WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(&first_name)
    .bind(&last_name)
    .bind(&date_of_birth)
    .bind(placement.campus)
    .bind(placement.department)
    .bind(body.program_id)
    .bind(&body.status)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE users SET display_name = $2, updated_at = now() WHERE id = $1")
        .bind(user_id)
        .bind(display_name(&first_name, &last_name))
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "student.updated",
        "user",
        &user_id.to_string(),
        json!({
            "first_name": first_name,
            "last_name": last_name,
            "date_of_birth": date_of_birth,
            "campus_id": placement.campus,
            "department_id": placement.department,
            "program_id": body.program_id,
            "status": body.status,
        }),
    )
    .await?;
    let detail = fetch_detail(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LinkedGuardian {
    pub guardian: GuardianLink,
    /// Only for a newly created guardian account; shown once.
    pub temporary_password: Option<String>,
    /// The new guardian's sign-in details were emailed.
    pub credentials_sent: bool,
}

/// Links an existing guardian, or creates and links a new one.
#[utoipa::path(
    post,
    path = "/v1/students/{id}/guardians",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = GuardianInput,
    params(("id" = Uuid, Path, description = "Student's user id"), SendCredentialsQuery),
    responses(
        (status = 201, description = "Linked", body = LinkedGuardian),
        (status = 403, description = "Missing student.admit there", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails),
        (status = 409, description = "Already linked, or the username or email is taken", body = ProblemDetails),
        (status = 422, description = "Invalid input or unknown guardian", body = ProblemDetails)
    )
)]
async fn link_guardian(
    State(state): State<AppState>,
    access: Access,
    Path(user_id): Path<Uuid>,
    Query(query): Query<SendCredentialsQuery>,
    Json(input): Json<GuardianInput>,
) -> Result<(StatusCode, Json<LinkedGuardian>), ApiError> {
    let password = guardian_passwords(std::slice::from_ref(&input))
        .await?
        .pop()
        .flatten();

    let mut tx = access.db().begin().await?;
    let student = fetch_student(&mut tx, user_id).await?;
    access.require(keys::STUDENT_ADMIT, &student_resource(&student))?;
    let (guardian, credentials) = add_guardian(&access, &mut tx, user_id, &input, password).await?;
    let link: GuardianLink = sqlx::query_as(guardian_link_select!(
        "WHERE sg.student_user_id = $1 AND sg.guardian_user_id = $2"
    ))
    .bind(user_id)
    .bind(guardian)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut credentials_sent = false;
    if let (true, Some(new)) = (query.send_credentials, &credentials) {
        credentials_sent = credentials::send_to_user(
            &state,
            &access.user.tenant,
            new.user_id,
            &new.temporary_password,
            Occasion::NewAccount,
        )
        .await?;
    }
    Ok((
        StatusCode::CREATED,
        Json(LinkedGuardian {
            guardian: link,
            temporary_password: credentials.map(|c| c.temporary_password),
            credentials_sent,
        }),
    ))
}

/// Unlinks a guardian. The guardian's account stays.
#[utoipa::path(
    delete,
    path = "/v1/students/{id}/guardians/{guardian_id}",
    tag = "admissions",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Student's user id"),
        ("guardian_id" = Uuid, Path, description = "Guardian's user id")
    ),
    responses(
        (status = 204, description = "Unlinked"),
        (status = 403, description = "Missing student.admit there", body = ProblemDetails),
        (status = 404, description = "No such student or link", body = ProblemDetails),
        (status = 409, description = "A minor's last guardian with recorded consent", body = ProblemDetails)
    )
)]
async fn unlink_guardian(
    access: Access,
    Path((user_id, guardian)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    // Serialises changes to this student's guardians.
    sqlx::query("SELECT 1 FROM students WHERE user_id = $1 FOR UPDATE")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let student = fetch_student(&mut tx, user_id).await?;
    access.require(keys::STUDENT_ADMIT, &student_resource(&student))?;

    let deleted = sqlx::query(
        "DELETE FROM student_guardians WHERE student_user_id = $1 AND guardian_user_id = $2",
    )
    .bind(user_id)
    .bind(guardian)
    .execute(&mut *tx)
    .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound(
            "This guardian isn't linked to the student".into(),
        ));
    }
    if student.minor && !has_consented_guardian(&mut tx, user_id).await? {
        return Err(ApiError::Conflict(
            "A minor must keep a guardian whose consent is recorded; link another first".into(),
        ));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "guardian.unlinked",
        "user",
        &user_id.to_string(),
        json!({ "guardian_user_id": guardian }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct GuardianQuery {
    /// Exact email address (case-insensitive).
    pub email: Option<String>,
    /// Exact phone number; formatting is ignored.
    pub phone: Option<String>,
}

/// Finds existing guardians by exact email or phone, e.g. to link a sibling's parent.
#[utoipa::path(
    get,
    path = "/v1/guardians",
    tag = "admissions",
    security(("bearer" = [])),
    params(GuardianQuery),
    responses(
        (status = 200, description = "Matching guardians (at most 20)", body = [Guardian]),
        (status = 403, description = "Missing student.admit", body = ProblemDetails),
        (status = 422, description = "No email or phone given", body = ProblemDetails)
    )
)]
async fn find_guardians(
    access: Access,
    Query(query): Query<GuardianQuery>,
) -> Result<Json<Vec<Guardian>>, ApiError> {
    access.require_anywhere(keys::STUDENT_ADMIT)?;
    let email = query
        .email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty())
        .map(str::to_ascii_lowercase);
    let phone = normalise_phone(query.phone.as_deref())?;
    if email.is_none() && phone.is_none() {
        return Err(ApiError::Unprocessable(
            "Search by email address or phone number".into(),
        ));
    }
    let guardians = sqlx::query_as(guardian_select!(
        "WHERE ($1::text IS NOT NULL AND lower(u.email) = $1) \
            OR ($2::text IS NOT NULL AND g.phone = $2) \
         ORDER BY g.guardian_id LIMIT 20"
    ))
    .bind(email)
    .bind(phone)
    .fetch_all(access.db())
    .await?;
    Ok(Json(guardians))
}

/// Students linked to the signed-in guardian.
#[utoipa::path(
    get,
    path = "/v1/me/students",
    tag = "admissions",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The guardian's students (empty for other accounts)", body = [Student])
    )
)]
async fn my_students(access: Access) -> Result<Json<Vec<Student>>, ApiError> {
    let students = sqlx::query_as(student_select!(
        "JOIN student_guardians sg ON sg.student_user_id = st.user_id \
         WHERE sg.guardian_user_id = $1 ORDER BY st.first_name, st.student_id"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(students))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birth_dates_must_be_real_days() {
        for valid in ["2016-05-20", "2000-02-29", "1900-01-01", " 2012-12-31 "] {
            assert!(
                normalise_birth_date(Some(valid)).is_ok_and(|d| d.is_some()),
                "{valid}"
            );
        }
        for invalid in [
            "2016-02-30",
            "1900-02-29",
            "2016-13-01",
            "2016-5-20",
            "20-05-2016",
            "2016-+1-01",
            "1899-12-31",
        ] {
            assert!(normalise_birth_date(Some(invalid)).is_err(), "{invalid}");
        }
        assert!(matches!(normalise_birth_date(Some("  ")), Ok(None)));
    }

    #[test]
    fn phones_are_normalised() {
        assert_eq!(
            normalise_phone(Some(" +92 (300) 123-4567 ")).expect("valid"),
            Some("+923001234567".to_owned())
        );
        assert_eq!(
            normalise_phone(Some("0300.1234567")).expect("valid"),
            Some("03001234567".to_owned())
        );
        for invalid in [
            "12345",
            "+92 300 abc 4567",
            "++923001234567",
            "1234567890123456",
        ] {
            assert!(normalise_phone(Some(invalid)).is_err(), "{invalid}");
        }
        assert!(matches!(normalise_phone(None), Ok(None)));
    }

    #[test]
    fn relationships_are_lower_cased() {
        assert_eq!(normalise_relationship(" Mother ").expect("valid"), "mother");
        assert!(normalise_relationship(" ").is_err());
        assert!(normalise_relationship(&"x".repeat(51)).is_err());
    }
}
