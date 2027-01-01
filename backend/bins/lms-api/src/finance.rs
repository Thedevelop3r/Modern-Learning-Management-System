//! Finance (PLAN.md §6): fee structures, invoices, fee status
//! and defaulter lists. `finance.manage` and the `finance_officer` system
//! role have existed since the very first RBAC slice with nothing behind
//! them yet — this is that module. Online payments are out of scope: marking an
//! invoice paid is a manual staff action recording that money changed hands
//! elsewhere (cash, a bank transfer, a cheque), not a payment gateway
//! integration.
//!
//! Scoped like `promotion.rs`'s program levels: a fee structure's resource
//! is its program's department (organisation-wide if the structure has no
//! program — every active student, not just one program's). An ad-hoc
//! invoice (no fee structure behind it) is scoped to the student's own
//! department, matching `students::student_resource`.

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
use crate::audit;
use crate::authz::Access;
use crate::programs::{current_department, program_resource};
use crate::students::{fetch_student, guardian_can_view, is_calendar_date, student_resource};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_fee_structures, create_fee_structure))
        .routes(routes!(update_fee_structure, delete_fee_structure))
        .routes(routes!(generate_invoices))
        .routes(routes!(list_invoices, create_invoice))
        .routes(routes!(mark_invoice_paid))
        .routes(routes!(waive_invoice))
        .routes(routes!(defaulters))
        .routes(routes!(my_invoices))
        .routes(routes!(guardian_student_invoices))
        .routes(routes!(get_fee_reminder_settings, update_fee_reminder_settings))
}

fn normalise_category(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "category must be 1–100 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

fn normalise_description(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "description must be 1–200 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

/// Positive, finite, and no more precise than the `numeric(12, 2)` column
/// backing it — rejects a client-sent `10.005` rather than silently storing
/// whatever Postgres happens to round it to.
fn validate_amount(amount: f64) -> Result<f64, ApiError> {
    if !(amount.is_finite() && amount > 0.0) {
        return Err(ApiError::Unprocessable(
            "amount must be a positive number".into(),
        ));
    }
    if ((amount * 100.0).round() - amount * 100.0).abs() > f64::EPSILON {
        return Err(ApiError::Unprocessable(
            "amount must have at most 2 decimal places".into(),
        ));
    }
    Ok(amount)
}

fn normalise_date(value: &str, field: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if is_calendar_date(value) {
        Ok(value.to_owned())
    } else {
        Err(ApiError::Unprocessable(format!("{field} uses YYYY-MM-DD")))
    }
}

async fn term_exists(conn: &mut PgConnection, term_id: Uuid) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM terms WHERE id = $1)")
            .bind(term_id)
            .fetch_one(&mut *conn)
            .await?,
    )
}

/// The resource a fee structure (or an invoice generated from one) is
/// managed under: its program's department, or the whole organisation for
/// an organisation-wide structure (`program_id` `None`).
async fn structure_resource(
    conn: &mut PgConnection,
    program_id: Option<Uuid>,
) -> Result<mlms_rbac::Resource, ApiError> {
    let Some(program_id) = program_id else {
        return Ok(mlms_rbac::Resource::ORGANIZATION);
    };
    let department_id = current_department(conn, program_id).await?;
    program_resource(conn, department_id).await
}

// ---------- Fee structures ----------

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct FeeStructure {
    pub id: Uuid,
    /// `null` for an organisation-wide structure.
    pub program_id: Option<Uuid>,
    pub term_id: Uuid,
    #[schema(example = "Tuition")]
    pub category: String,
    pub amount: f64,
    /// `YYYY-MM-DD`.
    pub due_on: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct FeeStructureBody {
    /// Omit for an organisation-wide structure (every active student).
    #[serde(default)]
    pub program_id: Option<Uuid>,
    pub term_id: Uuid,
    #[schema(example = "Tuition")]
    pub category: String,
    pub amount: f64,
    /// `YYYY-MM-DD`.
    pub due_on: String,
}

struct ValidFeeStructure {
    category: String,
    amount: f64,
    due_on: String,
}

fn validate_structure(body: &FeeStructureBody) -> Result<ValidFeeStructure, ApiError> {
    Ok(ValidFeeStructure {
        category: normalise_category(&body.category)?,
        amount: validate_amount(body.amount)?,
        due_on: normalise_date(&body.due_on, "due_on")?,
    })
}

macro_rules! fee_structure_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, program_id, term_id, category, amount::float8 AS amount, \
             to_char(due_on, 'YYYY-MM-DD') AS due_on FROM fee_structures ",
            $rest
        )
    };
}

async fn fetch_fee_structure(conn: &mut PgConnection, id: Uuid) -> Result<FeeStructure, ApiError> {
    sqlx::query_as(fee_structure_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such fee structure".into()))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct FeeStructureQuery {
    pub term_id: Option<Uuid>,
    pub program_id: Option<Uuid>,
}

/// Fee structures, newest first. Staff sees only what they hold
/// `finance.manage` for; an unscoped list needs it anywhere.
#[utoipa::path(
    get,
    path = "/v1/fee-structures",
    tag = "finance",
    security(("bearer" = [])),
    params(FeeStructureQuery),
    responses(
        (status = 200, description = "Fee structures", body = [FeeStructure]),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails)
    )
)]
async fn list_fee_structures(
    access: Access,
    Query(query): Query<FeeStructureQuery>,
) -> Result<Json<Vec<FeeStructure>>, ApiError> {
    access.require_anywhere(keys::FINANCE_MANAGE)?;
    let structures: Vec<FeeStructure> = sqlx::query_as(fee_structure_select!(
        "WHERE ($1::uuid IS NULL OR term_id = $1) \
         AND ($2::uuid IS NULL OR program_id = $2) ORDER BY created_at DESC"
    ))
    .bind(query.term_id)
    .bind(query.program_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(structures))
}

#[utoipa::path(
    post,
    path = "/v1/fee-structures",
    tag = "finance",
    security(("bearer" = [])),
    request_body = FeeStructureBody,
    responses(
        (status = 201, description = "Created", body = FeeStructure),
        (status = 403, description = "Missing finance.manage there", body = ProblemDetails),
        (status = 404, description = "No such program or term", body = ProblemDetails),
        (status = 422, description = "Invalid category, amount or date", body = ProblemDetails)
    )
)]
async fn create_fee_structure(
    access: Access,
    Json(body): Json<FeeStructureBody>,
) -> Result<(StatusCode, Json<FeeStructure>), ApiError> {
    let valid = validate_structure(&body)?;
    let mut tx = access.db().begin().await?;
    if let Some(program_id) = body.program_id {
        // Confirms the program exists (`current_department` 404s otherwise)
        // before resolving the resource it's managed under.
        current_department(&mut tx, program_id).await?;
    }
    if !term_exists(&mut tx, body.term_id).await? {
        return Err(ApiError::NotFound("No such term".into()));
    }
    let resource = structure_resource(&mut tx, body.program_id).await?;
    access.require(keys::FINANCE_MANAGE, &resource)?;

    let id = new_id();
    sqlx::query(
        "INSERT INTO fee_structures (id, program_id, term_id, category, amount, due_on, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6::date, $7)",
    )
    .bind(id)
    .bind(body.program_id)
    .bind(body.term_id)
    .bind(&valid.category)
    .bind(valid.amount)
    .bind(&valid.due_on)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "fee_structure.created",
        "fee_structure",
        &id.to_string(),
        json!({
            "program_id": body.program_id, "term_id": body.term_id,
            "category": valid.category, "amount": valid.amount,
        }),
    )
    .await?;
    let structure = fetch_fee_structure(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(structure)))
}

#[utoipa::path(
    patch,
    path = "/v1/fee-structures/{id}",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Fee structure id")),
    request_body = FeeStructureBody,
    responses(
        (status = 200, description = "Updated", body = FeeStructure),
        (status = 403, description = "Missing finance.manage there", body = ProblemDetails),
        (status = 404, description = "No such fee structure, program or term", body = ProblemDetails),
        (status = 422, description = "Invalid category, amount or date", body = ProblemDetails)
    )
)]
async fn update_fee_structure(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<FeeStructureBody>,
) -> Result<Json<FeeStructure>, ApiError> {
    let valid = validate_structure(&body)?;
    let mut tx = access.db().begin().await?;
    let existing = fetch_fee_structure(&mut tx, id).await?;
    // Require the permission at both the old and the new scope: moving a
    // structure into a department the caller can't manage shouldn't be a
    // way around the check that would have refused creating it there.
    let existing_resource = structure_resource(&mut tx, existing.program_id).await?;
    access.require(keys::FINANCE_MANAGE, &existing_resource)?;
    if let Some(program_id) = body.program_id {
        current_department(&mut tx, program_id).await?;
    }
    if !term_exists(&mut tx, body.term_id).await? {
        return Err(ApiError::NotFound("No such term".into()));
    }
    let new_resource = structure_resource(&mut tx, body.program_id).await?;
    access.require(keys::FINANCE_MANAGE, &new_resource)?;

    sqlx::query(
        "UPDATE fee_structures SET program_id = $2, term_id = $3, category = $4, \
         amount = $5, due_on = $6::date, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(body.program_id)
    .bind(body.term_id)
    .bind(&valid.category)
    .bind(valid.amount)
    .bind(&valid.due_on)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "fee_structure.updated",
        "fee_structure",
        &id.to_string(),
        json!({
            "program_id": body.program_id, "term_id": body.term_id,
            "category": valid.category, "amount": valid.amount,
        }),
    )
    .await?;
    let structure = fetch_fee_structure(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(structure))
}

#[utoipa::path(
    delete,
    path = "/v1/fee-structures/{id}",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Fee structure id")),
    responses(
        (status = 204, description = "Deleted — invoices already generated from it are kept, just detached"),
        (status = 403, description = "Missing finance.manage there", body = ProblemDetails),
        (status = 404, description = "No such fee structure", body = ProblemDetails)
    )
)]
async fn delete_fee_structure(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let existing = fetch_fee_structure(&mut tx, id).await?;
    let resource = structure_resource(&mut tx, existing.program_id).await?;
    access.require(keys::FINANCE_MANAGE, &resource)?;

    sqlx::query("DELETE FROM fee_structures WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "fee_structure.deleted",
        "fee_structure",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Invoices ----------

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Invoice {
    pub id: Uuid,
    pub student_user_id: Uuid,
    pub student_name: String,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub term_id: Uuid,
    pub fee_structure_id: Option<Uuid>,
    pub description: String,
    pub amount: f64,
    /// `YYYY-MM-DD`.
    pub due_on: String,
    /// `pending`, `paid` or `waived`.
    pub status: String,
    /// Computed, not stored: `pending` and past `due_on`.
    pub overdue: bool,
    /// `YYYY-MM-DD`; `null` unless paid.
    pub paid_on: Option<String>,
    pub paid_note: Option<String>,
}

macro_rules! invoice_select {
    ($rest:literal) => {
        concat!(
            "SELECT i.id, i.student_user_id, u.display_name AS student_name, \
             st.student_id, i.term_id, i.fee_structure_id, i.description, \
             i.amount::float8 AS amount, to_char(i.due_on, 'YYYY-MM-DD') AS due_on, \
             i.status, (i.status = 'pending' AND i.due_on < current_date) AS overdue, \
             to_char(i.paid_on, 'YYYY-MM-DD') AS paid_on, i.paid_note \
             FROM invoices i \
             JOIN students st ON st.user_id = i.student_user_id \
             JOIN users u ON u.id = st.user_id ",
            $rest
        )
    };
}

async fn fetch_invoice(conn: &mut PgConnection, id: Uuid) -> Result<Invoice, ApiError> {
    sqlx::query_as(invoice_select!("WHERE i.id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such invoice".into()))
}

/// The resource an invoice is managed under: its fee structure's, if it has
/// one, else the student's own department (an ad-hoc charge).
async fn invoice_resource(
    conn: &mut PgConnection,
    fee_structure_id: Option<Uuid>,
    student_department: Option<Uuid>,
) -> Result<mlms_rbac::Resource, ApiError> {
    match fee_structure_id {
        Some(fee_structure_id) => {
            let structure = fetch_fee_structure(conn, fee_structure_id).await?;
            structure_resource(conn, structure.program_id).await
        }
        None => program_resource(conn, student_department).await,
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct InvoiceBody {
    pub student_user_id: Uuid,
    pub term_id: Uuid,
    pub description: String,
    pub amount: f64,
    /// `YYYY-MM-DD`.
    pub due_on: String,
}

#[utoipa::path(
    post,
    path = "/v1/invoices",
    tag = "finance",
    security(("bearer" = [])),
    request_body = InvoiceBody,
    responses(
        (status = 201, description = "Created (ad-hoc, not from a fee structure)", body = Invoice),
        (status = 403, description = "Missing finance.manage there", body = ProblemDetails),
        (status = 404, description = "No such student or term", body = ProblemDetails),
        (status = 422, description = "Invalid description, amount or date", body = ProblemDetails)
    )
)]
async fn create_invoice(
    access: Access,
    Json(body): Json<InvoiceBody>,
) -> Result<(StatusCode, Json<Invoice>), ApiError> {
    let description = normalise_description(&body.description)?;
    let amount = validate_amount(body.amount)?;
    let due_on = normalise_date(&body.due_on, "due_on")?;
    let mut tx = access.db().begin().await?;
    let student = fetch_student(&mut tx, body.student_user_id).await?;
    if !term_exists(&mut tx, body.term_id).await? {
        return Err(ApiError::NotFound("No such term".into()));
    }
    access.require(keys::FINANCE_MANAGE, &student_resource(&student))?;

    let id = new_id();
    sqlx::query(
        "INSERT INTO invoices (id, student_user_id, term_id, description, amount, due_on, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6::date, $7)",
    )
    .bind(id)
    .bind(body.student_user_id)
    .bind(body.term_id)
    .bind(&description)
    .bind(amount)
    .bind(&due_on)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "invoice.created",
        "invoice",
        &id.to_string(),
        json!({
            "student_user_id": body.student_user_id, "term_id": body.term_id,
            "description": description, "amount": amount,
        }),
    )
    .await?;
    let invoice = fetch_invoice(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(invoice)))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GeneratedInvoices {
    /// Newly created this run; students already billed from this structure
    /// (a prior run) are skipped, not duplicated.
    pub created: Vec<Invoice>,
}

/// Bills every active student in the fee structure's program (or, for an
/// organisation-wide structure, every active student) — one invoice per
/// student, idempotent per structure: running it again only bills students
/// who don't already have one from this structure (a newly-admitted
/// student, say), matching `promotion.rs::promote_level`'s own bulk-run
/// shape.
#[utoipa::path(
    post,
    path = "/v1/fee-structures/{id}/generate-invoices",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Fee structure id")),
    responses(
        (status = 201, description = "Invoices created this run (already-billed students are skipped)", body = GeneratedInvoices),
        (status = 403, description = "Missing finance.manage there", body = ProblemDetails),
        (status = 404, description = "No such fee structure", body = ProblemDetails)
    )
)]
async fn generate_invoices(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<(StatusCode, Json<GeneratedInvoices>), ApiError> {
    let mut tx = access.db().begin().await?;
    let structure = fetch_fee_structure(&mut tx, id).await?;
    let resource = structure_resource(&mut tx, structure.program_id).await?;
    access.require(keys::FINANCE_MANAGE, &resource)?;

    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM students \
         WHERE status = 'active' AND ($1::uuid IS NULL OR program_id = $1)",
    )
    .bind(structure.program_id)
    .fetch_all(&mut *tx)
    .await?;

    let mut created = Vec::new();
    for student_id in candidates {
        let invoice_id = new_id();
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO invoices \
                 (id, student_user_id, term_id, fee_structure_id, description, amount, due_on, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::date, $8) \
             ON CONFLICT (fee_structure_id, student_user_id) WHERE fee_structure_id IS NOT NULL \
             DO NOTHING \
             RETURNING id",
        )
        .bind(invoice_id)
        .bind(student_id)
        .bind(structure.term_id)
        .bind(structure.id)
        .bind(&structure.category)
        .bind(structure.amount)
        .bind(&structure.due_on)
        .bind(access.user_id())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(invoice_id) = inserted else { continue };
        created.push(fetch_invoice(&mut tx, invoice_id).await?);
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "fee_structure.invoices_generated",
        "fee_structure",
        &id.to_string(),
        json!({ "created": created.len() }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(GeneratedInvoices { created })))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct InvoiceQuery {
    pub student_id: Option<Uuid>,
    pub term_id: Option<Uuid>,
    /// `pending`, `paid` or `waived`.
    pub status: Option<String>,
}

/// Invoices, newest first. Scoped to one student (their own department must
/// be within reach) if `student_id` is given, else `finance.manage`
/// anywhere.
#[utoipa::path(
    get,
    path = "/v1/invoices",
    tag = "finance",
    security(("bearer" = [])),
    params(InvoiceQuery),
    responses(
        (status = 200, description = "Invoices", body = [Invoice]),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn list_invoices(
    access: Access,
    Query(query): Query<InvoiceQuery>,
) -> Result<Json<Vec<Invoice>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    if let Some(student_id) = query.student_id {
        let student = fetch_student(&mut conn, student_id).await?;
        access.require(keys::FINANCE_MANAGE, &student_resource(&student))?;
    } else {
        access.require_anywhere(keys::FINANCE_MANAGE)?;
    }
    let invoices: Vec<Invoice> = sqlx::query_as(invoice_select!(
        "WHERE ($1::uuid IS NULL OR i.student_user_id = $1) \
           AND ($2::uuid IS NULL OR i.term_id = $2) \
           AND ($3::text IS NULL OR i.status = $3) \
         ORDER BY i.created_at DESC"
    ))
    .bind(query.student_id)
    .bind(query.term_id)
    .bind(&query.status)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(invoices))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MarkPaidBody {
    /// `YYYY-MM-DD`; omit for today.
    pub paid_on: Option<String>,
    #[schema(example = "Paid in cash at the front office")]
    pub note: Option<String>,
}

async fn require_pending(conn: &mut PgConnection, id: Uuid) -> Result<Invoice, ApiError> {
    let invoice = fetch_invoice(&mut *conn, id).await?;
    if invoice.status != "pending" {
        return Err(ApiError::Conflict(format!(
            "This invoice is already {}",
            invoice.status
        )));
    }
    Ok(invoice)
}

#[utoipa::path(
    post,
    path = "/v1/invoices/{id}/mark-paid",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")),
    request_body = MarkPaidBody,
    responses(
        (status = 200, description = "Marked paid", body = Invoice),
        (status = 403, description = "Missing finance.manage there", body = ProblemDetails),
        (status = 404, description = "No such invoice", body = ProblemDetails),
        (status = 409, description = "Already paid or waived", body = ProblemDetails),
        (status = 422, description = "Invalid date or note", body = ProblemDetails)
    )
)]
async fn mark_invoice_paid(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<MarkPaidBody>,
) -> Result<Json<Invoice>, ApiError> {
    let note = match body.note.as_deref().map(str::trim) {
        Some(note) if !note.is_empty() => {
            if note.chars().count() > 500 {
                return Err(ApiError::Unprocessable(
                    "note must be at most 500 characters".into(),
                ));
            }
            Some(note.to_owned())
        }
        _ => None,
    };
    let paid_on = match body.paid_on.as_deref() {
        Some(date) => Some(normalise_date(date, "paid_on")?),
        None => None,
    };
    let mut tx = access.db().begin().await?;
    let invoice = require_pending(&mut tx, id).await?;
    let student_department = fetch_student(&mut tx, invoice.student_user_id)
        .await?
        .department_id;
    let resource = invoice_resource(&mut tx, invoice.fee_structure_id, student_department).await?;
    access.require(keys::FINANCE_MANAGE, &resource)?;

    sqlx::query(
        "UPDATE invoices SET status = 'paid', \
         paid_on = COALESCE($2::date, current_date), paid_note = $3, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&paid_on)
    .bind(&note)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "invoice.paid",
        "invoice",
        &id.to_string(),
        json!({ "paid_on": paid_on, "note": note }),
    )
    .await?;
    let updated = fetch_invoice(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(updated))
}

#[utoipa::path(
    post,
    path = "/v1/invoices/{id}/waive",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")),
    responses(
        (status = 200, description = "Waived — no longer owed, not counted as paid", body = Invoice),
        (status = 403, description = "Missing finance.manage there", body = ProblemDetails),
        (status = 404, description = "No such invoice", body = ProblemDetails),
        (status = 409, description = "Already paid or waived", body = ProblemDetails)
    )
)]
async fn waive_invoice(access: Access, Path(id): Path<Uuid>) -> Result<Json<Invoice>, ApiError> {
    let mut tx = access.db().begin().await?;
    let invoice = require_pending(&mut tx, id).await?;
    let student_department = fetch_student(&mut tx, invoice.student_user_id)
        .await?
        .department_id;
    let resource = invoice_resource(&mut tx, invoice.fee_structure_id, student_department).await?;
    access.require(keys::FINANCE_MANAGE, &resource)?;

    sqlx::query("UPDATE invoices SET status = 'waived', updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "invoice.waived",
        "invoice",
        &id.to_string(),
        json!({}),
    )
    .await?;
    let updated = fetch_invoice(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(updated))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DefaulterEntry {
    pub student_user_id: Uuid,
    pub student_name: String,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    /// Overdue invoices this student has outstanding.
    pub overdue_count: i64,
    /// Their combined amount.
    pub overdue_total: f64,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DefaultersQuery {
    pub term_id: Option<Uuid>,
}

/// Students with at least one overdue (`pending`, past `due_on`) invoice,
/// worst first. `finance.manage` needed anywhere — this report can span
/// every department at once.
#[utoipa::path(
    get,
    path = "/v1/finance/defaulters",
    tag = "finance",
    security(("bearer" = [])),
    params(DefaultersQuery),
    responses(
        (status = 200, description = "Defaulters, highest overdue total first", body = [DefaulterEntry]),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails)
    )
)]
async fn defaulters(
    access: Access,
    Query(query): Query<DefaultersQuery>,
) -> Result<Json<Vec<DefaulterEntry>>, ApiError> {
    access.require_anywhere(keys::FINANCE_MANAGE)?;
    let entries = sqlx::query_as(
        "SELECT i.student_user_id, u.display_name AS student_name, st.student_id, \
                count(*) AS overdue_count, sum(i.amount)::float8 AS overdue_total \
         FROM invoices i \
         JOIN students st ON st.user_id = i.student_user_id \
         JOIN users u ON u.id = st.user_id \
         WHERE i.status = 'pending' AND i.due_on < current_date \
           AND ($1::uuid IS NULL OR i.term_id = $1) \
         GROUP BY i.student_user_id, u.display_name, st.student_id \
         ORDER BY overdue_total DESC",
    )
    .bind(query.term_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(entries))
}

/// The signed-in student's own invoices, newest first.
#[utoipa::path(
    get,
    path = "/v1/me/invoices",
    tag = "finance",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The signed-in student's invoices", body = [Invoice]),
        (status = 404, description = "The signed-in user isn't a student", body = ProblemDetails)
    )
)]
async fn my_invoices(access: Access) -> Result<Json<Vec<Invoice>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    fetch_student(&mut conn, access.user_id()).await?;
    let invoices = sqlx::query_as(invoice_select!(
        "WHERE i.student_user_id = $1 ORDER BY i.created_at DESC"
    ))
    .bind(access.user_id())
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(invoices))
}

/// A linked student's invoices, for their guardian (PLAN.md §6's
/// guardian portal's "fee status" bullet) — the same shape as
/// [`my_invoices`], gated by [`guardian_can_view`] instead of the
/// signed-in user being the student themselves.
#[utoipa::path(
    get,
    path = "/v1/guardian/students/{id}/invoices",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "The student's invoices", body = [Invoice]),
        (status = 403, description = "Not a guardian of this student", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn guardian_student_invoices(
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Json<Vec<Invoice>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    fetch_student(&mut conn, student_id).await?;
    if !guardian_can_view(&mut conn, access.user_id(), student_id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    let invoices = sqlx::query_as(invoice_select!(
        "WHERE i.student_user_id = $1 ORDER BY i.created_at DESC"
    ))
    .bind(student_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(invoices))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FeeReminderSettings {
    pub enabled: bool,
    /// Number of days before `due_on` to send upcoming-invoice reminders (e.g. `[7, 1]`).
    pub days_before_due: Vec<i32>,
    /// Interval in days between overdue reminders after `due_on` has passed (1–90).
    pub remind_overdue_every_days: i32,
}

/// Returns the organisation's automatic fee reminder schedule.
#[utoipa::path(
    get,
    path = "/v1/finance/reminder-settings",
    tag = "finance",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Current fee reminder settings", body = FeeReminderSettings),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails)
    )
)]
async fn get_fee_reminder_settings(access: Access) -> Result<Json<FeeReminderSettings>, ApiError> {
    access.require(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)?;
    let settings: FeeReminderSettings = sqlx::query_as(
        "SELECT enabled, days_before_due, remind_overdue_every_days \
         FROM fee_reminder_settings WHERE singleton",
    )
    .fetch_one(access.db())
    .await?;
    Ok(Json(settings))
}

/// Updates the organisation's automatic fee reminder schedule.
#[utoipa::path(
    put,
    path = "/v1/finance/reminder-settings",
    tag = "finance",
    security(("bearer" = [])),
    request_body = FeeReminderSettings,
    responses(
        (status = 200, description = "Updated fee reminder settings", body = FeeReminderSettings),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails),
        (status = 422, description = "Invalid reminder schedule", body = ProblemDetails)
    )
)]
async fn update_fee_reminder_settings(
    access: Access,
    Json(mut body): Json<FeeReminderSettings>,
) -> Result<Json<FeeReminderSettings>, ApiError> {
    access.require(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)?;
    if !(1..=90).contains(&body.remind_overdue_every_days) {
        return Err(ApiError::Unprocessable(
            "remind_overdue_every_days must be between 1 and 90".into(),
        ));
    }
    if body.days_before_due.len() > 10 {
        return Err(ApiError::Unprocessable(
            "At most 10 days_before_due values are allowed".into(),
        ));
    }
    for &days in &body.days_before_due {
        if !(0..=90).contains(&days) {
            return Err(ApiError::Unprocessable(
                "days_before_due values must be between 0 and 90".into(),
            ));
        }
    }
    body.days_before_due.sort_unstable();
    body.days_before_due.dedup();

    let mut tx = access.db().begin().await?;
    let updated: FeeReminderSettings = sqlx::query_as(
        "UPDATE fee_reminder_settings \
         SET enabled = $1, days_before_due = $2, remind_overdue_every_days = $3, updated_at = now() \
         WHERE singleton \
         RETURNING enabled, days_before_due, remind_overdue_every_days",
    )
    .bind(body.enabled)
    .bind(&body.days_before_due)
    .bind(body.remind_overdue_every_days)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "fee_reminder_settings.updated",
        "fee_reminder_settings",
        "singleton",
        json!({
            "enabled": updated.enabled,
            "days_before_due": updated.days_before_due,
            "remind_overdue_every_days": updated.remind_overdue_every_days,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(updated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_and_descriptions_are_checked() {
        assert_eq!(
            normalise_category(" Tuition ").expect("valid category"),
            "Tuition"
        );
        assert!(normalise_category("  ").is_err());
        assert!(normalise_category(&"x".repeat(101)).is_err());
        assert_eq!(
            normalise_description(" Late fee ").expect("valid description"),
            "Late fee"
        );
        assert!(normalise_description("").is_err());
        assert!(normalise_description(&"x".repeat(201)).is_err());
    }

    #[test]
    fn amounts_must_be_positive_with_at_most_two_decimals() {
        assert_eq!(validate_amount(1500.0).expect("valid amount"), 1500.0);
        assert_eq!(validate_amount(1500.5).expect("valid amount"), 1500.5);
        assert_eq!(validate_amount(1500.55).expect("valid amount"), 1500.55);
        assert!(validate_amount(0.0).is_err());
        assert!(validate_amount(-5.0).is_err());
        assert!(validate_amount(f64::NAN).is_err());
        assert!(validate_amount(f64::INFINITY).is_err());
        assert!(validate_amount(1500.555).is_err());
    }

    #[test]
    fn dates_use_the_shared_calendar_check() {
        assert_eq!(
            normalise_date("2026-12-31", "due_on").expect("valid date"),
            "2026-12-31"
        );
        assert!(normalise_date("31-12-2026", "due_on").is_err());
        assert!(normalise_date("2026-13-01", "due_on").is_err());
    }
}
