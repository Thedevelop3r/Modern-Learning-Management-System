//! Bulk student admission from CSV (PLAN.md §6), with up to two guardians
//! per row.
//!
//! Rows follow the rules of single admissions: minors need a guardian whose
//! consent is recorded. A guardian whose email address or phone number
//! matches an existing guardian, including one created by an earlier row
//! (a sibling's parent), is linked instead of created. See
//! [`crate::csv_import`] for dry runs and rollback.
//!
//! Every import's report is also
//! persisted to `bulk_imports` and re-fetchable via
//! [`student_import_report`], so a dropped connection right after a big
//! import doesn't lose the results forever. This is *not* queued-job
//! processing: moving the row
//! processing itself onto `mlms_jobs`/`bins/workers` would mean
//! `insert_student`'s `Access`-, RBAC- and audit-dependent logic running
//! outside a request, in a different binary crate that doesn't depend on
//! this one -- `bins/workers` has no way to reach `Access`, `authz`,
//! `audit` or `students::insert_student` at all today, and extracting them
//! into a shared library crate is a refactor big and security-sensitive
//! enough to deserve its own change. The import itself stays exactly as
//! synchronous and as within-one-transaction as before; only its report
//! gained a durable home.

use axum::Json;
use axum::extract::{Path, Query};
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
use crate::accounts::{self, Subject, Templates};
use crate::audit;
use crate::authz::Access;
use crate::csv_import::{self, Passwords, Record, Units};
use crate::students::{self, GuardianInput, NewStudent, StudentDetail};

const COLUMNS: &[&str] = &[
    "first_name",
    "last_name",
    "date_of_birth",
    "email",
    "username",
    "campus",
    "department",
    "program",
    "guardian_first_name",
    "guardian_last_name",
    "guardian_email",
    "guardian_phone",
    "guardian_relationship",
    "guardian_consent",
    "guardian2_first_name",
    "guardian2_last_name",
    "guardian2_email",
    "guardian2_phone",
    "guardian2_relationship",
    "guardian2_consent",
];

/// Column prefixes of the guardians a row may name.
const GUARDIANS: [&str; 2] = ["guardian", "guardian2"];
const GUARDIAN_FIELDS: [&str; 6] = [
    "first_name",
    "last_name",
    "email",
    "phone",
    "relationship",
    "consent",
];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(import_students))
        .routes(routes!(student_import_report))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct StudentImportQuery {
    /// Validate and show the generated values without saving (default `true`).
    pub dry_run: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StudentImportReport {
    /// This import's id, for re-fetching its report later
    /// ([`student_import_report`]) if this response is lost.
    pub id: Uuid,
    /// The students were admitted: not a dry run, and every row succeeded.
    pub committed: bool,
    pub rows: Vec<StudentImportRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StudentImportRow {
    /// Line in the file where the row starts (the header is line 1).
    pub line: usize,
    /// The student as admitted (or as they would be); `null` for failed rows.
    pub student: Option<StudentDetail>,
    /// Only when committed; shown once -- never persisted, so a fetch of a
    /// past report ([`student_import_report`]) never carries it either,
    /// even for a committed import.
    pub temporary_password: Option<String>,
    /// Guardian accounts this row created (linked guardians aren't listed).
    pub new_guardians: Vec<ImportedGuardian>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportedGuardian {
    pub user_id: Uuid,
    pub username: String,
    /// Only when committed; shown once -- see
    /// [`StudentImportRow::temporary_password`].
    pub temporary_password: Option<String>,
}

/// A copy of `report` with every `temporary_password` stripped, for
/// persisting to `bulk_imports` -- a password is shown once, in the
/// original response only, and a persisted report is re-fetchable
/// indefinitely, so it must never carry one, committed import or not.
fn redact_passwords(report: &StudentImportReport) -> StudentImportReport {
    StudentImportReport {
        id: report.id,
        committed: report.committed,
        rows: report
            .rows
            .iter()
            .map(|row| StudentImportRow {
                line: row.line,
                student: row.student.clone(),
                temporary_password: None,
                new_guardians: row
                    .new_guardians
                    .iter()
                    .map(|guardian| ImportedGuardian {
                        user_id: guardian.user_id,
                        username: guardian.username.clone(),
                        temporary_password: None,
                    })
                    .collect(),
                errors: row.errors.clone(),
            })
            .collect(),
    }
}

/// Persists a redacted copy of `report` to `bulk_imports`. Best-effort:
/// failing to save the durable copy shouldn't fail an import that already
/// succeeded (or already ran, for a dry run) and already has its full
/// report in the response about to be sent.
async fn persist_report(
    db: &sqlx::PgPool,
    submitted_by: Uuid,
    dry_run: bool,
    report: &StudentImportReport,
) {
    let redacted = redact_passwords(report);
    let payload = match serde_json::to_value(&redacted) {
        Ok(payload) => payload,
        Err(err) => {
            tracing::error!("serializing a student import report failed: {err:#}");
            return;
        }
    };
    if let Err(err) = sqlx::query(
        "INSERT INTO bulk_imports (id, kind, dry_run, committed, submitted_by, report) \
         VALUES ($1, 'student', $2, $3, $4, $5)",
    )
    .bind(report.id)
    .bind(dry_run)
    .bind(report.committed)
    .bind(submitted_by)
    .bind(payload)
    .execute(db)
    .await
    {
        tracing::error!("persisting a student import report failed: {err:#}");
    }
}

/// Header row with `first_name` (required) and any of `last_name`,
/// `date_of_birth` (`YYYY-MM-DD`), `email`, `username`, `campus`,
/// `department` and `program` (codes), and for up to two guardians
/// `guardian_first_name`, `guardian_last_name`, `guardian_email`,
/// `guardian_phone`, `guardian_relationship`, `guardian_consent` (yes/no),
/// then the same with `guardian2_`.
#[utoipa::path(
    post,
    path = "/v1/students/import",
    tag = "admissions",
    security(("bearer" = [])),
    params(StudentImportQuery),
    request_body(content = String, content_type = "text/csv"),
    responses(
        (status = 200, description = "Per-row results; `committed` says whether the students were admitted", body = StudentImportReport),
        (status = 403, description = "Missing student.admit", body = ProblemDetails),
        (status = 422, description = "Unreadable file, unknown or missing columns, or too many rows", body = ProblemDetails)
    )
)]
async fn import_students(
    access: Access,
    Query(query): Query<StudentImportQuery>,
    body: String,
) -> Result<Json<StudentImportReport>, ApiError> {
    access.require_anywhere(keys::STUDENT_ADMIT)?;
    let dry_run = query.dry_run.unwrap_or(true);
    let rows = csv_import::parse(&body, COLUMNS, "first_name")?;
    // One password per student and per guardian that might be created.
    let accounts_needed: usize = rows
        .iter()
        .map(|row| {
            1 + GUARDIANS
                .iter()
                .filter(|prefix| names_guardian(row, prefix))
                .count()
        })
        .sum();
    let mut passwords = Passwords::prepare(dry_run, accounts_needed).await?;

    let mut tx = access.db().begin().await?;
    let units = Units::load(&mut tx).await?;
    let templates = accounts::load_patterns(&mut tx, Subject::Student)
        .await?
        .parse()?;
    let mut report = Vec::with_capacity(rows.len());
    for row in &rows {
        let result = import_row(&access, &mut tx, &templates, &units, row, &mut passwords).await?;
        report.push(result.unwrap_or_else(|errors| StudentImportRow {
            line: row.line,
            student: None,
            temporary_password: None,
            new_guardians: Vec::new(),
            errors,
        }));
    }

    let admitted = report.iter().filter(|row| row.errors.is_empty()).count();
    let committed = !dry_run && admitted == rows.len();
    if committed {
        audit::record(
            &mut tx,
            access.user_id(),
            "students.imported",
            "student",
            "import",
            json!({ "count": admitted }),
        )
        .await?;
        tx.commit().await?;
    } else {
        tx.rollback().await?;
        for row in &mut report {
            row.temporary_password = None;
            for guardian in &mut row.new_guardians {
                guardian.temporary_password = None;
            }
        }
    }
    let report = StudentImportReport {
        id: new_id(),
        committed,
        rows: report,
    };
    persist_report(access.db(), access.user_id(), dry_run, &report).await;
    Ok(Json(report))
}

/// A past import's report, by id -- see [`persist_report`] for why this
/// exists and what it deliberately never returns.
#[utoipa::path(
    get,
    path = "/v1/students/import/{id}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Bulk import id")),
    responses(
        (status = 200, description = "The import's persisted report; temporary passwords are never included, even for a committed import (they were shown once, in the original response only)", body = StudentImportReport),
        (status = 403, description = "Missing student.admit", body = ProblemDetails),
        (status = 404, description = "No such import", body = ProblemDetails)
    )
)]
async fn student_import_report(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<StudentImportReport>, ApiError> {
    access.require_anywhere(keys::STUDENT_ADMIT)?;
    let report: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT report FROM bulk_imports WHERE id = $1 AND kind = 'student'")
            .bind(id)
            .fetch_optional(access.db())
            .await?;
    let (report,) = report.ok_or_else(|| ApiError::NotFound("No such import".into()))?;
    let report: StudentImportReport =
        serde_json::from_value(report).map_err(|err| ApiError::Internal(anyhow::anyhow!(err)))?;
    Ok(Json(report))
}

fn guardian_value<'r>(row: &'r Record, prefix: &str, field: &str) -> Option<&'r str> {
    row.get(&format!("{prefix}_{field}"))
}

fn names_guardian(row: &Record, prefix: &str) -> bool {
    GUARDIAN_FIELDS
        .iter()
        .any(|field| guardian_value(row, prefix, field).is_some())
}

/// Admits one row in a savepoint. Row problems come back as `Ok(Err(..))`;
/// database and other internal failures abort the import.
async fn import_row(
    access: &Access,
    conn: &mut PgConnection,
    templates: &Templates,
    units: &Units,
    row: &Record,
    passwords: &mut Passwords,
) -> Result<Result<StudentImportRow, Vec<String>>, ApiError> {
    let mut errors = Vec::new();
    let campus_id = csv_import::lookup(row.get("campus"), |c| units.campus(c), &mut errors);
    let department_id =
        csv_import::lookup(row.get("department"), |c| units.department(c), &mut errors);
    let program_id = csv_import::lookup(row.get("program"), |c| units.program(c), &mut errors);
    let mut guardians = Vec::new();
    for prefix in GUARDIANS {
        if !names_guardian(row, prefix) {
            continue;
        }
        match guardian_input(&mut *conn, row, prefix).await? {
            Ok(guardian) => guardians.push(guardian),
            Err(message) => errors.push(message),
        }
    }
    if !errors.is_empty() {
        return Ok(Err(errors));
    }

    let (temporary_password, password_hash) = passwords.take()?;
    let mut guardian_passwords = Vec::with_capacity(guardians.len());
    for guardian in &guardians {
        guardian_passwords.push(match guardian.guardian_user_id {
            Some(_) => None,
            None => {
                let (password, hash) = passwords.take()?;
                Some((password.unwrap_or_default(), hash))
            }
        });
    }
    let input = NewStudent {
        first_name: row.text("first_name"),
        last_name: row.text("last_name"),
        date_of_birth: row.get("date_of_birth"),
        campus_id,
        department_id,
        program_id,
        username: row.get("username"),
        email: row.get("email"),
        guardians: &guardians,
    };

    let mut savepoint = conn.begin().await?;
    match students::insert_student(
        access,
        &mut savepoint,
        templates,
        &input,
        password_hash,
        guardian_passwords,
    )
    .await
    {
        Ok(admission) => {
            savepoint.commit().await?;
            Ok(Ok(StudentImportRow {
                line: row.line,
                student: Some(admission.student),
                temporary_password,
                new_guardians: admission
                    .new_guardians
                    .into_iter()
                    .map(|guardian| ImportedGuardian {
                        user_id: guardian.user_id,
                        username: guardian.username,
                        temporary_password: Some(guardian.temporary_password),
                    })
                    .collect(),
                errors: Vec::new(),
            }))
        }
        Err(err) => {
            savepoint.rollback().await?;
            csv_import::row_message(err).map(|message| Err(vec![message]))
        }
    }
}

/// The guardian in a row's `{prefix}_*` columns: an existing guardian with the
/// same email address or phone number, or a new one.
async fn guardian_input(
    conn: &mut PgConnection,
    row: &Record,
    prefix: &str,
) -> Result<Result<GuardianInput, String>, ApiError> {
    let label = if prefix == "guardian" {
        "Guardian"
    } else {
        "Second guardian"
    };
    let value = |field: &str| guardian_value(row, prefix, field).map(str::to_owned);
    let Some(consent_recorded) = csv_import::parse_flag(value("consent").as_deref()) else {
        return Ok(Err(format!("{label}: consent must be yes or no")));
    };
    let email = value("email").map(|email| email.to_ascii_lowercase());
    let phone = match students::normalise_phone(value("phone").as_deref()) {
        Ok(phone) => phone,
        Err(err) => {
            return csv_import::row_message(err).map(|message| Err(format!("{label}: {message}")));
        }
    };

    let matches: Vec<Uuid> = if email.is_none() && phone.is_none() {
        Vec::new()
    } else {
        sqlx::query_scalar(
            "SELECT g.user_id FROM guardians g JOIN users u ON u.id = g.user_id \
             WHERE ($1::text IS NOT NULL AND lower(u.email) = $1) \
                OR ($2::text IS NOT NULL AND g.phone = $2) \
             LIMIT 2",
        )
        .bind(&email)
        .bind(&phone)
        .fetch_all(&mut *conn)
        .await?
    };
    if matches.len() > 1 {
        return Ok(Err(format!(
            "{label}: the email address and phone number belong to different guardians"
        )));
    }
    Ok(Ok(GuardianInput {
        guardian_user_id: matches.first().copied(),
        first_name: value("first_name"),
        last_name: value("last_name"),
        email,
        phone,
        username: None,
        relationship: value("relationship").unwrap_or_default(),
        consent_recorded,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::students::Student;

    #[test]
    fn redacting_a_report_strips_every_password_but_keeps_everything_else() {
        let student = Student {
            user_id: new_id(),
            student_id: "LHRGR5-001".into(),
            username: Some("zoya.khan".into()),
            email: None,
            display_name: "Zoya Khan".into(),
            first_name: "Zoya".into(),
            last_name: "Khan".into(),
            date_of_birth: Some("2016-05-20".into()),
            campus_id: None,
            department_id: None,
            program_id: None,
            current_level_id: None,
            status: "active".into(),
            account_status: "active".into(),
            must_change_password: true,
            admitted_on: "2026-09-28".into(),
            minor: true,
        };
        let report = StudentImportReport {
            id: new_id(),
            committed: true,
            rows: vec![StudentImportRow {
                line: 2,
                student: Some(StudentDetail {
                    student,
                    guardians: Vec::new(),
                }),
                temporary_password: Some("shown-once".into()),
                new_guardians: vec![ImportedGuardian {
                    user_id: new_id(),
                    username: "ayesha.khan".into(),
                    temporary_password: Some("also-shown-once".into()),
                }],
                errors: Vec::new(),
            }],
        };

        let redacted = redact_passwords(&report);

        assert_eq!(redacted.id, report.id);
        assert_eq!(redacted.committed, report.committed);
        assert_eq!(redacted.rows[0].line, report.rows[0].line);
        assert_eq!(
            redacted.rows[0]
                .student
                .as_ref()
                .map(|s| &s.student.username),
            Some(&Some("zoya.khan".to_owned()))
        );
        assert_eq!(redacted.rows[0].temporary_password, None);
        assert_eq!(redacted.rows[0].new_guardians[0].username, "ayesha.khan");
        assert_eq!(redacted.rows[0].new_guardians[0].temporary_password, None);
    }
}
