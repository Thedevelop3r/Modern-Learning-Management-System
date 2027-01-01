//! Sending-domain verification for organisation transactional email
//! (PLAN.md §5's own decision for Phase 1-3: "transactional email via SES
//! on the school's domain... school adds DKIM CNAMEs + SPF include +
//! DMARC; falls back to [the platform's own address] until verified").
//!
//! When `state.ses` is configured ([`mlms_config::SesSettings`]),
//! adding a domain calls Amazon SES's real `CreateEmailIdentity`: SES turns
//! on Easy DKIM and returns three real DKIM tokens, published as three
//! CNAME records rather than the scaffold's single made-up TXT record, and
//! verifying re-checks them with SES's own `GetEmailIdentity` instead of a
//! direct DNS lookup. Without SES configured (the default; the SES path
//! has not yet been tested against a live AWS account), this falls back exactly to its original scaffold: a
//! per-organisation random token in a `v=DKIM1; p=...` shaped TXT value
//! that is **not a real DKIM key pair**, verified with a direct DNS lookup
//! like the other two records below. Either way, what this phase delivers
//! end to end: an organisation adds a domain, gets DNS records to publish,
//! and once they're all verified, `credentials.rs`'s outgoing
//! account/password emails switch from the platform's shared address to
//! `no-reply@{domain}`.
//!
//! Three records must all verify:
//! - **DKIM**: with SES configured, three CNAME records
//!   (`{token}._domainkey.{domain}` -> `{token}.dkim.amazonses.com`),
//!   verified through the SES API. Without it, the scaffold's single TXT
//!   record at `{selector}._domainkey.{domain}`, verified by direct DNS
//!   lookup (the same `mlms_domains::Verifier` the custom-domains feature
//!   already uses -- see `domains.rs` -- just checking different record
//!   names).
//! - **SPF** at the domain's own apex: a TXT record starting `v=spf1` that
//!   includes this platform's own SPF host ([`SPF_INCLUDE_HOST`]). Always
//!   DNS-checked directly -- SES doesn't manage SPF.
//! - **DMARC** at `_dmarc.{domain}`: a TXT record starting `v=DMARC1`.
//!   Always DNS-checked directly -- SES doesn't manage DMARC either.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_domains::CheckError;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::domains::tenant_id;

/// The host this platform's own SPF record would designate as an
/// authorised sender -- a scaffold placeholder: nothing in this codebase
/// actually relays outgoing mail through a host that publishes it yet.
const SPF_INCLUDE_HOST: &str = "spf.modernlms.app";

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            get_mail_domain,
            add_mail_domain,
            delete_mail_domain
        ))
        .routes(routes!(verify_mail_domain))
}

fn require_manage(access: &Access) -> Result<(), ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)
}

fn dkim_record_name(domain: &str, selector: &str) -> String {
    format!("{selector}._domainkey.{domain}")
}

fn dmarc_record_name(domain: &str) -> String {
    format!("_dmarc.{domain}")
}

async fn audit_mail_domain(
    access: &Access,
    action: &str,
    domain: &str,
    details: serde_json::Value,
) -> Result<(), ApiError> {
    // Mail domains are in the control database, so this is a separate
    // transaction (mirrors `domains.rs`'s own `audit_domain`).
    let mut tx = access.db().begin().await?;
    audit::record(
        &mut tx,
        access.user_id(),
        action,
        "mail_domain",
        domain,
        details,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DnsRecord {
    /// `TXT` for SPF/DMARC and the scaffold DKIM record, `CNAME` for a
    /// real SES-issued DKIM token -- see this module's own doc comment.
    #[serde(rename = "type")]
    kind: &'static str,
    name: String,
    value: String,
}

/// Columns of [`MailDomainRow`], after `SELECT` or `RETURNING`.
macro_rules! mail_domain_columns {
    () => {
        "domain, status, dkim_selector, dkim_token, dkim_tokens, check_error"
    };
}

#[derive(sqlx::FromRow)]
struct MailDomainRow {
    domain: String,
    status: String,
    dkim_selector: String,
    dkim_token: String,
    /// SES-issued Easy DKIM tokens, when this domain was added
    /// with `state.ses` configured. `None` for every domain added without
    /// it -- `dkim_selector`/`dkim_token` above are the scaffold fallback
    /// used in that case.
    dkim_tokens: Option<Vec<String>>,
    check_error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MailDomain {
    pub domain: String,
    /// `pending_verification`, `verified` or `failed`.
    pub status: String,
    pub check_error: Option<String>,
    /// Publish all three before verifying.
    pub dns_records: Vec<DnsRecord>,
}

/// Amazon SES's own fixed target host for Easy DKIM CNAME records.
const SES_DKIM_TARGET_SUFFIX: &str = "dkim.amazonses.com";

impl MailDomainRow {
    fn into_mail_domain(self) -> MailDomain {
        let mut dns_records = Vec::new();
        match &self.dkim_tokens {
            Some(tokens) if !tokens.is_empty() => {
                for token in tokens {
                    dns_records.push(DnsRecord {
                        kind: "CNAME",
                        name: dkim_record_name(&self.domain, token),
                        value: format!("{token}.{SES_DKIM_TARGET_SUFFIX}"),
                    });
                }
            }
            _ => dns_records.push(DnsRecord {
                kind: "TXT",
                name: dkim_record_name(&self.domain, &self.dkim_selector),
                value: format!("v=DKIM1; p={}", self.dkim_token),
            }),
        }
        dns_records.push(DnsRecord {
            kind: "TXT",
            name: self.domain.clone(),
            value: format!("v=spf1 include:{SPF_INCLUDE_HOST} ~all"),
        });
        dns_records.push(DnsRecord {
            kind: "TXT",
            name: dmarc_record_name(&self.domain),
            value: "v=DMARC1; p=none".to_owned(),
        });
        MailDomain {
            domain: self.domain,
            status: self.status,
            check_error: self.check_error,
            dns_records,
        }
    }
}

async fn find(control: &PgPool, tenant: Uuid) -> Result<MailDomainRow, ApiError> {
    sqlx::query_as(concat!(
        "SELECT ",
        mail_domain_columns!(),
        " FROM mail_domains WHERE organization_id = $1"
    ))
    .bind(tenant)
    .fetch_optional(control)
    .await?
    .ok_or_else(|| ApiError::NotFound("No sending domain has been added".into()))
}

/// The organisation's sending domain, if it has added one.
#[utoipa::path(
    get,
    path = "/v1/mail-domain",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The sending domain and its DNS records", body = MailDomain),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No sending domain has been added", body = ProblemDetails)
    )
)]
async fn get_mail_domain(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<MailDomain>, ApiError> {
    require_manage(&access)?;
    Ok(Json(
        find(&state.control, tenant_id(&access))
            .await?
            .into_mail_domain(),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddMailDomainBody {
    pub domain: String,
}

fn normalise_domain(input: &str) -> Result<String, ApiError> {
    let domain = input.trim().trim_end_matches('.').to_ascii_lowercase();
    let plain = !domain.contains(|c: char| c == ':' || c == '/' || c.is_whitespace());
    if domain.is_empty() || !domain.contains('.') || !plain {
        return Err(ApiError::Unprocessable(
            "domain must be a plain domain name such as hps.edu.pk, without a scheme or path"
                .into(),
        ));
    }
    Ok(domain)
}

/// Adds the organisation's sending domain, generating the DNS records to
/// publish. An organisation may have at most one; remove it before adding
/// another.
#[utoipa::path(
    post,
    path = "/v1/mail-domain",
    tag = "administration",
    security(("bearer" = [])),
    request_body = AddMailDomainBody,
    responses(
        (status = 201, description = "Added; publish the DNS records, then verify", body = MailDomain),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 409, description = "This organisation already has a sending domain", body = ProblemDetails),
        (status = 422, description = "Not a usable domain name", body = ProblemDetails)
    )
)]
async fn add_mail_domain(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<AddMailDomainBody>,
) -> Result<(StatusCode, Json<MailDomain>), ApiError> {
    require_manage(&access)?;
    let domain = normalise_domain(&body.domain)?;
    let tenant = tenant_id(&access);

    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mail_domains WHERE organization_id = $1)")
            .bind(tenant)
            .fetch_one(&state.control)
            .await?;
    if exists {
        return Err(ApiError::Conflict(
            "This organisation already has a sending domain; remove it before adding another"
                .into(),
        ));
    }

    let selector = format!("mlms{:08x}", rand::random::<u32>());
    let token = mlms_domains::new_token();

    // Real SES domain identity, best-effort: a failure here (or
    // SES not being configured at all) just leaves `dkim_tokens` unset, so
    // this domain gets the scaffold TXT record instead -- never blocks
    // adding the domain itself.
    let dkim_tokens = match &state.ses {
        Some(ses) => match ses.create_email_identity(&domain).await {
            Ok(identity) if !identity.tokens.is_empty() => Some(identity.tokens),
            Ok(_) => {
                tracing::warn!(
                    domain = %domain,
                    "SES returned no DKIM tokens for this identity; falling back to the scaffold token"
                );
                None
            }
            Err(err) => {
                tracing::warn!(
                    domain = %domain,
                    error = %err,
                    "creating the SES domain identity failed; falling back to the scaffold token"
                );
                None
            }
        },
        None => None,
    };

    let row: MailDomainRow = sqlx::query_as(concat!(
        "INSERT INTO mail_domains (id, organization_id, domain, dkim_selector, dkim_token, dkim_tokens) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING ",
        mail_domain_columns!()
    ))
    .bind(new_id())
    .bind(tenant)
    .bind(&domain)
    .bind(&selector)
    .bind(&token)
    .bind(&dkim_tokens)
    .fetch_one(&state.control)
    .await?;

    audit_mail_domain(&access, "mail_domain.added", &domain, json!({})).await?;
    Ok((StatusCode::CREATED, Json(row.into_mail_domain())))
}

/// Removes the organisation's sending domain. Outgoing mail reverts to the
/// platform's own shared address.
#[utoipa::path(
    delete,
    path = "/v1/mail-domain",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No sending domain has been added", body = ProblemDetails)
    )
)]
async fn delete_mail_domain(
    State(state): State<AppState>,
    access: Access,
) -> Result<StatusCode, ApiError> {
    require_manage(&access)?;
    let tenant = tenant_id(&access);
    let row = find(&state.control, tenant).await?;
    sqlx::query("DELETE FROM mail_domains WHERE organization_id = $1")
        .bind(tenant)
        .execute(&state.control)
        .await?;
    crate::mail_sender::invalidate(tenant);
    if let (Some(ses), Some(tokens)) = (&state.ses, &row.dkim_tokens)
        && !tokens.is_empty()
        && let Err(err) = ses.delete_email_identity(&row.domain).await
    {
        tracing::warn!(domain = %row.domain, error = %err, "deleting the SES domain identity failed");
    }
    audit_mail_domain(&access, "mail_domain.removed", &row.domain, json!({})).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, thiserror::Error)]
enum RecordCheckError {
    #[error(transparent)]
    Lookup(#[from] CheckError),
    #[error(
        "No DKIM TXT record was found at {0}, or it doesn't carry this domain's token. DNS changes can take up to an hour to appear."
    )]
    Dkim(String),
    #[error(
        "Amazon SES hasn't verified this domain's DKIM CNAME records yet for {0}. DNS changes can take up to 72 hours to appear to SES."
    )]
    DkimNotVerified(String),
    #[error("Checking DKIM verification with Amazon SES failed: {0}")]
    Ses(mlms_mail::SesError),
    #[error("The SPF TXT record at {0} doesn't include {SPF_INCLUDE_HOST}.")]
    Spf(String),
    #[error("No DMARC TXT record was found at {0} (it must start with v=DMARC1).")]
    Dmarc(String),
}

async fn check_records(state: &AppState, row: &MailDomainRow) -> Result<(), RecordCheckError> {
    match (&row.dkim_tokens, &state.ses) {
        (Some(tokens), Some(ses)) if !tokens.is_empty() => {
            let identity = ses
                .get_email_identity(&row.domain)
                .await
                .map_err(RecordCheckError::Ses)?;
            if !identity.verified {
                return Err(RecordCheckError::DkimNotVerified(row.domain.clone()));
            }
        }
        _ => {
            let dkim_name = dkim_record_name(&row.domain, &row.dkim_selector);
            let dkim_values = state.verifier.txt_records(&dkim_name).await?;
            let expected = format!("p={}", row.dkim_token);
            if !dkim_values.iter().any(|value| value.contains(&expected)) {
                return Err(RecordCheckError::Dkim(dkim_name));
            }
        }
    }

    let spf_values = state.verifier.txt_records(&row.domain).await?;
    if !spf_values
        .iter()
        .any(|value| value.starts_with("v=spf1") && value.contains(SPF_INCLUDE_HOST))
    {
        return Err(RecordCheckError::Spf(row.domain.clone()));
    }

    let dmarc_name = dmarc_record_name(&row.domain);
    let dmarc_values = state.verifier.txt_records(&dmarc_name).await?;
    if !dmarc_values
        .iter()
        .any(|value| value.starts_with("v=DMARC1"))
    {
        return Err(RecordCheckError::Dmarc(dmarc_name));
    }
    Ok(())
}

/// Looks up the three DNS records now; verifying all three switches
/// outgoing mail to `no-reply@{domain}`.
#[utoipa::path(
    post,
    path = "/v1/mail-domain/verify",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Verified", body = MailDomain),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No sending domain has been added", body = ProblemDetails),
        (status = 422, description = "A record is missing or wrong; the detail says which", body = ProblemDetails)
    )
)]
async fn verify_mail_domain(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<MailDomain>, ApiError> {
    require_manage(&access)?;
    let tenant = tenant_id(&access);
    let row = find(&state.control, tenant).await?;

    if let Err(err) = check_records(&state, &row).await {
        sqlx::query(
            "UPDATE mail_domains SET status = 'failed', check_error = $2, \
             last_checked_at = now() WHERE organization_id = $1",
        )
        .bind(tenant)
        .bind(err.to_string())
        .execute(&state.control)
        .await?;
        crate::mail_sender::invalidate(tenant);
        return Err(ApiError::Unprocessable(err.to_string()));
    }

    let verified: MailDomainRow = sqlx::query_as(concat!(
        "UPDATE mail_domains SET status = 'verified', \
         verified_at = coalesce(verified_at, now()), last_checked_at = now(), \
         check_error = NULL, failed_checks = 0 WHERE organization_id = $1 RETURNING ",
        mail_domain_columns!()
    ))
    .bind(tenant)
    .fetch_one(&state.control)
    .await?;
    crate::mail_sender::invalidate(tenant);
    if row.status != "verified" {
        audit_mail_domain(
            &access,
            "mail_domain.verified",
            &row.domain,
            json!({ "previous_status": row.status }),
        )
        .await?;
    }
    Ok(Json(verified.into_mail_domain()))
}
