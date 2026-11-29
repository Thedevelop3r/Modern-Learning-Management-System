//! Bulk staff import from CSV (PLAN.md §4). See [`crate::csv_import`]
//! for dry runs, rollback and limits.
//!
//! Every import's report is also
//! persisted to `bulk_imports` and re-fetchable via [`staff_import_report`]
//! -- see `student_import.rs`'s own module doc comment for why this is a
//! durable-report feature and not queued-job processing (that was
//! investigated and found blocked
//! without extracting `Access`/RBAC/audit-dependent logic that lives only
//! inside `lms-api`'s own binary crate into a shared library, a refactor
//! judged too large and too security-sensitive to attempt blind).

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
use crate::assignments::AssignmentBody;
use crate::audit;
use crate::authz::Access;
use crate::csv_import::{self, Passwords, Record, Units};
use crate::staff::{self, NewStaff, StaffMember};

const COLUMNS: &[&str] = &[
    "first_name",
    "last_name",
    "email",
    "username",
    "job_title",
    "campus",
    "department",
    "roles",
];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(import_staff))
        .routes(routes!(staff_import_report))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ImportQuery {
    /// Validate and show the generated values without saving (default `true`).
    pub dry_run: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportReport {
    /// This import's id, for re-fetching its report later
    /// ([`staff_import_report`]) if this response is lost.
    pub id: Uuid,
    /// The accounts were saved: not a dry run, and every row succeeded.
    pub committed: bool,
    pub rows: Vec<ImportRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportRow {
    /// Line in the file where the row starts (the header is line 1).
    pub line: usize,
    /// The account as it is (or would be) created; `null` for failed rows.
    pub staff: Option<StaffMember>,
    /// Only when committed; shown once -- never persisted, so a fetch of a
    /// past report ([`staff_import_report`]) never carries it either, even
    /// for a committed import.
    pub temporary_password: Option<String>,
    pub errors: Vec<String>,
}

/// A copy of `report` with every `temporary_password` stripped, for
/// persisting to `bulk_imports` -- see `student_import.rs`'s own
/// `redact_passwords` for why.
fn redact_passwords(report: &ImportReport) -> ImportReport {
    ImportReport {
        id: report.id,
        committed: report.committed,
        rows: report
            .rows
            .iter()
            .map(|row| ImportRow {
                line: row.line,
                staff: row.staff.clone(),
                temporary_password: None,
                errors: row.errors.clone(),
            })
            .collect(),
    }
}

/// Persists a redacted copy of `report` to `bulk_imports`. Best-effort, same
/// as `student_import.rs`'s own `persist_report`.
async fn persist_report(
    db: &sqlx::PgPool,
    submitted_by: Uuid,
    dry_run: bool,
    report: &ImportReport,
) {
    let redacted = redact_passwords(report);
    let payload = match serde_json::to_value(&redacted) {
        Ok(payload) => payload,
        Err(err) => {
            tracing::error!("serializing a staff import report failed: {err:#}");
            return;
        }
    };
    if let Err(err) = sqlx::query(
        "INSERT INTO bulk_imports (id, kind, dry_run, committed, submitted_by, report) \
         VALUES ($1, 'staff', $2, $3, $4, $5)",
    )
    .bind(report.id)
    .bind(dry_run)
    .bind(report.committed)
    .bind(submitted_by)
    .bind(payload)
    .execute(db)
    .await
    {
        tracing::error!("persisting a staff import report failed: {err:#}");
    }
}

/// Header row with `first_name` (required) and any of `last_name`, `email`,
/// `username`, `job_title`, `campus` and `department` (codes) and `roles`
/// (`teacher; registrar@campus:MAIN; head_of_department@department:SCI`).
/// Column names are case-insensitive; spaces may replace underscores.
#[utoipa::path(
    post,
    path = "/v1/staff/import",
    tag = "people",
    security(("bearer" = [])),
    params(ImportQuery),
    request_body(content = String, content_type = "text/csv"),
    responses(
        (status = 200, description = "Per-row results; `committed` says whether the accounts were saved", body = ImportReport),
        (status = 403, description = "Missing user.manage", body = ProblemDetails),
        (status = 422, description = "Unreadable file, unknown or missing columns, or too many rows", body = ProblemDetails)
    )
)]
async fn import_staff(
    access: Access,
    Query(query): Query<ImportQuery>,
    body: String,
) -> Result<Json<ImportReport>, ApiError> {
    access.require_anywhere(keys::USER_MANAGE)?;
    let dry_run = query.dry_run.unwrap_or(true);
    let rows = csv_import::parse(&body, COLUMNS, "first_name")?;
    let mut passwords = Passwords::prepare(dry_run, rows.len()).await?;

    let mut tx = access.db().begin().await?;
    let units = Units::load(&mut tx).await?;
    let templates = accounts::load_patterns(&mut tx, Subject::Staff)
        .await?
        .parse()?;
    let mut report = Vec::with_capacity(rows.len());
    for row in &rows {
        let result = create_row(&access, &mut tx, &templates, &units, row, &mut passwords).await?;
        report.push(result.unwrap_or_else(|errors| ImportRow {
            line: row.line,
            staff: None,
            temporary_password: None,
            errors,
        }));
    }

    let created = report.iter().filter(|row| row.errors.is_empty()).count();
    let committed = !dry_run && created == rows.len();
    if committed {
        audit::record(
            &mut tx,
            access.user_id(),
            "staff.imported",
            "staff",
            "import",
            json!({ "count": created }),
        )
        .await?;
        tx.commit().await?;
    } else {
        tx.rollback().await?;
        for row in &mut report {
            row.temporary_password = None;
        }
    }
    let report = ImportReport {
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
    path = "/v1/staff/import/{id}",
    tag = "people",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Bulk import id")),
    responses(
        (status = 200, description = "The import's persisted report; temporary passwords are never included, even for a committed import (they were shown once, in the original response only)", body = ImportReport),
        (status = 403, description = "Missing user.manage", body = ProblemDetails),
        (status = 404, description = "No such import", body = ProblemDetails)
    )
)]
async fn staff_import_report(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<ImportReport>, ApiError> {
    access.require_anywhere(keys::USER_MANAGE)?;
    let report: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT report FROM bulk_imports WHERE id = $1 AND kind = 'staff'")
            .bind(id)
            .fetch_optional(access.db())
            .await?;
    let (report,) = report.ok_or_else(|| ApiError::NotFound("No such import".into()))?;
    let report: ImportReport =
        serde_json::from_value(report).map_err(|err| ApiError::Internal(anyhow::anyhow!(err)))?;
    Ok(Json(report))
}

/// `teacher; registrar@campus:MAIN; head_of_department@department:SCI`
fn parse_roles(value: &str, units: &Units) -> Result<Vec<AssignmentBody>, String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (role, scope) = match entry.split_once('@') {
                Some((role, scope)) => (role.trim(), Some(scope.trim())),
                None => (entry, None),
            };
            let (scope_type, scope_id) = match scope {
                None => (None, None),
                Some(scope) => {
                    let (kind, code) = scope.split_once(':').ok_or_else(|| {
                        format!(
                            "Role scope \"{scope}\" should look like campus:CODE or department:CODE"
                        )
                    })?;
                    match kind.trim().to_ascii_lowercase().as_str() {
                        "campus" => (Some("campus"), Some(units.campus(code.trim())?)),
                        "department" => (Some("department"), Some(units.department(code.trim())?)),
                        other => return Err(format!("Unknown role scope \"{other}\"")),
                    }
                }
            };
            Ok(AssignmentBody {
                role: role.to_ascii_lowercase(),
                scope_type: scope_type.map(str::to_owned),
                scope_id,
            })
        })
        .collect()
}

/// Creates one row in a savepoint. Row problems come back as `Ok(Err(..))`;
/// database and other internal failures abort the import.
async fn create_row(
    access: &Access,
    conn: &mut PgConnection,
    templates: &Templates,
    units: &Units,
    row: &Record,
    passwords: &mut Passwords,
) -> Result<Result<ImportRow, Vec<String>>, ApiError> {
    let mut errors = Vec::new();
    let campus_id = csv_import::lookup(row.get("campus"), |c| units.campus(c), &mut errors);
    let department_id =
        csv_import::lookup(row.get("department"), |c| units.department(c), &mut errors);
    let roles = match row.get("roles").map(|roles| parse_roles(roles, units)) {
        None => Vec::new(),
        Some(Ok(roles)) => roles,
        Some(Err(err)) => {
            errors.push(err);
            Vec::new()
        }
    };
    if !errors.is_empty() {
        return Ok(Err(errors));
    }

    let (temporary_password, password_hash) = passwords.take()?;
    let input = NewStaff {
        first_name: row.text("first_name"),
        last_name: row.text("last_name"),
        job_title: row.get("job_title"),
        campus_id,
        department_id,
        username: row.get("username"),
        email: row.get("email"),
        roles: &roles,
    };
    let mut savepoint = conn.begin().await?;
    match staff::insert_staff(access, &mut savepoint, templates, &input, password_hash).await {
        Ok(member) => {
            savepoint.commit().await?;
            Ok(Ok(ImportRow {
                line: row.line,
                staff: Some(member),
                temporary_password,
                errors: Vec::new(),
            }))
        }
        Err(err) => {
            savepoint.rollback().await?;
            csv_import::row_message(err).map(|message| Err(vec![message]))
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    #[test]
    fn parses_scoped_roles() {
        let units = Units::from_codes(&[("MAIN", Uuid::nil())], &[("SCI", Uuid::max())], &[]);
        let roles = parse_roles(
            "Teacher; registrar@campus:main ;head_of_department@Department:SCI;",
            &units,
        )
        .expect("roles");
        let summary: Vec<_> = roles
            .iter()
            .map(|r| (r.role.as_str(), r.scope_type.as_deref(), r.scope_id))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("teacher", None, None),
                ("registrar", Some("campus"), Some(Uuid::nil())),
                ("head_of_department", Some("department"), Some(Uuid::max())),
            ]
        );
        for bad in ["teacher@MAIN", "teacher@planet:X", "teacher@campus:CITY"] {
            assert!(parse_roles(bad, &units).is_err(), "{bad}");
        }
    }

    #[test]
    fn redacting_a_report_strips_every_password_but_keeps_everything_else() {
        let staff = StaffMember {
            user_id: new_id(),
            staff_id: "GHS-SCI-2026-0042".into(),
            username: Some("sara.khan".into()),
            email: "sara.khan@example.com".into(),
            display_name: "Sara Khan".into(),
            first_name: "Sara".into(),
            last_name: "Khan".into(),
            job_title: Some("Teacher".into()),
            campus_id: None,
            department_id: None,
            status: "active".into(),
            must_change_password: true,
        };
        let report = ImportReport {
            id: new_id(),
            committed: true,
            rows: vec![ImportRow {
                line: 2,
                staff: Some(staff),
                temporary_password: Some("shown-once".into()),
                errors: Vec::new(),
            }],
        };

        let redacted = redact_passwords(&report);

        assert_eq!(redacted.id, report.id);
        assert_eq!(redacted.committed, report.committed);
        assert_eq!(
            redacted.rows[0].staff.as_ref().map(|s| &s.username),
            Some(&Some("sara.khan".to_owned()))
        );
        assert_eq!(redacted.rows[0].temporary_password, None);
    }
}
