//! Pluggable online fee payment gateways (Stripe, PayFast, JazzCash, EasyPaisa)
//! and manual bank-transfer receipt submissions with admin approval.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::students::guardian_can_view;

const VALID_PROVIDERS: &[&str] = &["stripe", "payfast", "jazzcash", "easypaisa", "bank_transfer"];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_payment_gateways))
        .routes(routes!(list_active_payment_gateways))
        .routes(routes!(upsert_payment_gateway))
        .routes(routes!(create_invoice_checkout))
        .routes(routes!(submit_invoice_receipt))
        .routes(routes!(list_payment_submissions))
        .routes(routes!(approve_payment_submission))
        .routes(routes!(reject_payment_submission))
}

fn validate_provider(provider: &str) -> Result<String, ApiError> {
    let p = provider.trim().to_ascii_lowercase();
    if VALID_PROVIDERS.contains(&p.as_str()) {
        Ok(p)
    } else {
        Err(ApiError::Unprocessable(
            "provider must be one of: stripe, payfast, jazzcash, easypaisa, bank_transfer".into(),
        ))
    }
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PaymentGatewayConfig {
    pub provider: String,
    pub enabled: bool,
    pub public_key: Option<String>,
    pub has_secret_key: bool,
    pub has_webhook_secret: bool,
    pub currency: String,
    pub bank_instructions: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ActivePaymentGateway {
    pub provider: String,
    pub currency: String,
    pub bank_instructions: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdatePaymentGatewayBody {
    pub enabled: bool,
    pub public_key: Option<String>,
    pub secret_key: Option<String>,
    pub webhook_secret: Option<String>,
    pub currency: Option<String>,
    pub bank_instructions: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CheckoutBody {
    pub provider: String,
    pub return_url: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckoutResponse {
    pub submission_id: Uuid,
    pub provider: String,
    pub reference: String,
    pub checkout_url: Option<String>,
    pub bank_instructions: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReceiptBody {
    pub reference: String,
    pub receipt_url: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PaymentSubmission {
    pub id: Uuid,
    pub invoice_id: Uuid,
    pub invoice_description: String,
    pub invoice_amount: f64,
    pub student_name: String,
    pub provider: String,
    pub reference: String,
    pub receipt_url: Option<String>,
    pub note: Option<String>,
    pub status: String,
    pub created_at: String,
}

#[utoipa::path(
    get,
    path = "/v1/finance/payment-gateways",
    tag = "finance",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Configured payment gateways", body = [PaymentGatewayConfig]),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails)
    )
)]
async fn list_payment_gateways(access: Access) -> Result<Json<Vec<PaymentGatewayConfig>>, ApiError> {
    access.require(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)?;
    let rows: Vec<PaymentGatewayConfig> = sqlx::query_as(
        "SELECT provider, enabled, public_key, \
                secret_key_sealed IS NOT NULL AS has_secret_key, \
                webhook_secret_sealed IS NOT NULL AS has_webhook_secret, \
                currency, bank_instructions \
         FROM payment_gateway_settings \
         ORDER BY provider",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    get,
    path = "/v1/finance/payment-gateways/active",
    tag = "finance",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Enabled payment options for students and guardians", body = [ActivePaymentGateway])
    )
)]
async fn list_active_payment_gateways(
    access: Access,
) -> Result<Json<Vec<ActivePaymentGateway>>, ApiError> {
    let rows: Vec<ActivePaymentGateway> = sqlx::query_as(
        "SELECT provider, currency, bank_instructions \
         FROM payment_gateway_settings \
         WHERE enabled = true \
         ORDER BY provider",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    put,
    path = "/v1/finance/payment-gateways/{provider}",
    tag = "finance",
    security(("bearer" = [])),
    params(("provider" = String, Path, description = "Provider key: stripe, payfast, jazzcash, easypaisa, or bank_transfer")),
    request_body = UpdatePaymentGatewayBody,
    responses(
        (status = 200, description = "Gateway configuration updated", body = PaymentGatewayConfig),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails),
        (status = 422, description = "Invalid provider or currency", body = ProblemDetails)
    )
)]
async fn upsert_payment_gateway(
    State(state): State<AppState>,
    access: Access,
    Path(provider): Path<String>,
    Json(body): Json<UpdatePaymentGatewayBody>,
) -> Result<Json<PaymentGatewayConfig>, ApiError> {
    access.require(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)?;
    let provider = validate_provider(&provider)?;
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("USD")
        .to_ascii_uppercase();
    if currency.len() < 3 || currency.len() > 10 {
        return Err(ApiError::Unprocessable("currency must be 3–10 characters".into()));
    }

    let sealed_secret = body
        .secret_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| state.secrets.seal(s.as_bytes()));
    let sealed_webhook = body
        .webhook_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| state.secrets.seal(s.as_bytes()));

    let mut tx = access.db().begin().await?;
    let row: PaymentGatewayConfig = sqlx::query_as(
        "INSERT INTO payment_gateway_settings \
            (provider, enabled, public_key, secret_key_sealed, webhook_secret_sealed, currency, bank_instructions, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, now()) \
         ON CONFLICT (provider) DO UPDATE SET \
            enabled = EXCLUDED.enabled, \
            public_key = EXCLUDED.public_key, \
            secret_key_sealed = COALESCE(EXCLUDED.secret_key_sealed, payment_gateway_settings.secret_key_sealed), \
            webhook_secret_sealed = COALESCE(EXCLUDED.webhook_secret_sealed, payment_gateway_settings.webhook_secret_sealed), \
            currency = EXCLUDED.currency, \
            bank_instructions = EXCLUDED.bank_instructions, \
            updated_at = now() \
         RETURNING provider, enabled, public_key, \
                   secret_key_sealed IS NOT NULL AS has_secret_key, \
                   webhook_secret_sealed IS NOT NULL AS has_webhook_secret, \
                   currency, bank_instructions",
    )
    .bind(&provider)
    .bind(body.enabled)
    .bind(body.public_key.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(sealed_secret)
    .bind(sealed_webhook)
    .bind(&currency)
    .bind(body.bank_instructions.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "finance.payment_gateway.updated",
        "payment_gateway",
        &provider,
        json!({ "enabled": row.enabled, "currency": row.currency }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(row))
}

#[utoipa::path(
    post,
    path = "/v1/invoices/{id}/checkout",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")),
    request_body = CheckoutBody,
    responses(
        (status = 201, description = "Checkout session created", body = CheckoutResponse),
        (status = 403, description = "Not permitted to pay this invoice", body = ProblemDetails),
        (status = 404, description = "Invoice not found", body = ProblemDetails),
        (status = 422, description = "Invoice is not pending or gateway is disabled", body = ProblemDetails)
    )
)]
async fn create_invoice_checkout(
    access: Access,
    Path(invoice_id): Path<Uuid>,
    Json(body): Json<CheckoutBody>,
) -> Result<(StatusCode, Json<CheckoutResponse>), ApiError> {
    let provider = validate_provider(&body.provider)?;
    let mut tx = access.db().begin().await?;

    let inv: Option<(Uuid, String, f64)> = sqlx::query_as(
        "SELECT student_user_id, status, amount::float8 FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((student_user_id, status, amount)) = inv else {
        return Err(ApiError::NotFound("Invoice not found".into()));
    };

    let allowed = access.user_id() == student_user_id
        || access.allows(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)
        || guardian_can_view(&mut *tx, access.user_id(), student_user_id).await?;
    if !allowed {
        return Err(ApiError::Forbidden(
            "Not permitted to initiate payment for this invoice".into(),
        ));
    }
    if status != "pending" {
        return Err(ApiError::Unprocessable(
            "Only pending invoices can be paid".into(),
        ));
    }

    let gw: Option<(bool, String, Option<String>)> = sqlx::query_as(
        "SELECT enabled, currency, bank_instructions \
         FROM payment_gateway_settings WHERE provider = $1",
    )
    .bind(&provider)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((enabled, currency, bank_instructions)) = gw else {
        return Err(ApiError::Unprocessable(
            "Selected payment gateway is not configured".into(),
        ));
    };
    if !enabled {
        return Err(ApiError::Unprocessable(
            "Selected payment gateway is currently disabled".into(),
        ));
    }

    let submission_id = new_id();
    let reference = format!("PAY-{}", &submission_id.simple().to_string()[..12].to_uppercase());
    let checkout_url = match provider.as_str() {
        "bank_transfer" => None,
        other => {
            let return_param = body.return_url.as_deref().unwrap_or("");
            Some(format!(
                "https://checkout.{other}.example/pay?ref={reference}&amount={amount:.2}&currency={currency}&return_url={return_param}"
            ))
        }
    };

    sqlx::query(
        "INSERT INTO payment_submissions (id, invoice_id, submitted_by, provider, reference, status) \
         VALUES ($1, $2, $3, $4, $5, 'pending')",
    )
    .bind(submission_id)
    .bind(invoice_id)
    .bind(access.user_id())
    .bind(&provider)
    .bind(&reference)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(CheckoutResponse {
            submission_id,
            provider,
            reference,
            checkout_url,
            bank_instructions,
        }),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/invoices/{id}/receipt",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")),
    request_body = ReceiptBody,
    responses(
        (status = 201, description = "Bank transfer receipt submitted for review"),
        (status = 403, description = "Not permitted to submit receipt", body = ProblemDetails),
        (status = 404, description = "Invoice not found", body = ProblemDetails),
        (status = 422, description = "Invalid reference or invoice not pending", body = ProblemDetails)
    )
)]
async fn submit_invoice_receipt(
    access: Access,
    Path(invoice_id): Path<Uuid>,
    Json(body): Json<ReceiptBody>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let reference = body.reference.trim();
    if reference.is_empty() || reference.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "reference must be 1–200 characters".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let inv: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT student_user_id, status FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((student_user_id, status)) = inv else {
        return Err(ApiError::NotFound("Invoice not found".into()));
    };

    let allowed = access.user_id() == student_user_id
        || access.allows(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)
        || guardian_can_view(&mut *tx, access.user_id(), student_user_id).await?;
    if !allowed {
        return Err(ApiError::Forbidden(
            "Not permitted to submit a receipt for this invoice".into(),
        ));
    }
    if status != "pending" {
        return Err(ApiError::Unprocessable(
            "Receipts can only be submitted for pending invoices".into(),
        ));
    }

    let id = new_id();
    sqlx::query(
        "INSERT INTO payment_submissions \
            (id, invoice_id, submitted_by, provider, reference, receipt_url, note, status) \
         VALUES ($1, $2, $3, 'bank_transfer', $4, $5, $6, 'pending')",
    )
    .bind(id)
    .bind(invoice_id)
    .bind(access.user_id())
    .bind(reference)
    .bind(body.receipt_url.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(body.note.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(json!({ "id": id, "status": "pending" }))))
}

#[utoipa::path(
    get,
    path = "/v1/finance/payment-submissions",
    tag = "finance",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Payment receipts and checkout submissions", body = [PaymentSubmission]),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails)
    )
)]
async fn list_payment_submissions(
    access: Access,
) -> Result<Json<Vec<PaymentSubmission>>, ApiError> {
    access.require(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)?;
    let rows: Vec<PaymentSubmission> = sqlx::query_as(
        "SELECT ps.id, ps.invoice_id, i.description AS invoice_description, \
                i.amount::float8 AS invoice_amount, \
                COALESCE(u.display_name, u.email, 'Student') AS student_name, \
                ps.provider, ps.reference, ps.receipt_url, ps.note, ps.status, \
                to_char(ps.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at \
         FROM payment_submissions ps \
         JOIN invoices i ON i.id = ps.invoice_id \
         JOIN users u ON u.id = i.student_user_id \
         ORDER BY ps.created_at DESC \
         LIMIT 200",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/v1/finance/payment-submissions/{id}/approve",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 200, description = "Payment approved and invoice marked paid"),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails),
        (status = 404, description = "Submission not found", body = ProblemDetails)
    )
)]
async fn approve_payment_submission(
    access: Access,
    Path(submission_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    access.require(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;

    let row: Option<(Uuid, String, String)> = sqlx::query_as(
        "UPDATE payment_submissions \
         SET status = 'approved', reviewed_by = $2, reviewed_at = now() \
         WHERE id = $1 AND status = 'pending' \
         RETURNING invoice_id, provider, reference",
    )
    .bind(submission_id)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((invoice_id, provider, reference)) = row else {
        return Err(ApiError::NotFound(
            "Pending payment submission not found".into(),
        ));
    };

    let paid_note = format!("Approved via {provider} ({reference})");
    sqlx::query(
        "UPDATE invoices \
         SET status = 'paid', paid_on = CURRENT_DATE, paid_note = $2, updated_at = now() \
         WHERE id = $1 AND status = 'pending'",
    )
    .bind(invoice_id)
    .bind(&paid_note)
    .execute(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "finance.payment_submission.approved",
        "payment_submission",
        &submission_id.to_string(),
        json!({ "invoice_id": invoice_id, "provider": provider, "reference": reference }),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(json!({ "id": submission_id, "invoice_id": invoice_id, "status": "approved" })))
}

#[utoipa::path(
    post,
    path = "/v1/finance/payment-submissions/{id}/reject",
    tag = "finance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Submission id")),
    responses(
        (status = 200, description = "Payment submission rejected"),
        (status = 403, description = "Missing finance.manage", body = ProblemDetails),
        (status = 404, description = "Submission not found", body = ProblemDetails)
    )
)]
async fn reject_payment_submission(
    access: Access,
    Path(submission_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    access.require(keys::FINANCE_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;

    let updated = sqlx::query(
        "UPDATE payment_submissions \
         SET status = 'rejected', reviewed_by = $2, reviewed_at = now() \
         WHERE id = $1 AND status = 'pending'",
    )
    .bind(submission_id)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::NotFound(
            "Pending payment submission not found".into(),
        ));
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "finance.payment_submission.rejected",
        "payment_submission",
        &submission_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(json!({ "id": submission_id, "status": "rejected" })))
}
