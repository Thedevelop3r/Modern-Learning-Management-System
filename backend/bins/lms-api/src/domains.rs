//! Custom domains (PLAN.md §5, ADR 0007): an organisation's admins add
//! hostnames, prove ownership with a DNS TXT record and choose a primary one.
//!
//! Domains live in the control database, so a hostname belongs to at most one
//! organisation. An unverified claim never blocks the real owner: adding a
//! hostname another organisation hasn't verified (or no longer serves)
//! replaces that claim, and only the TXT record decides who gets it.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use mlms_tenancy::{TenantHost, classify_host};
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

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_domains, add_domain))
        .routes(routes!(update_domain, delete_domain))
        .routes(routes!(verify_domain))
}

/// Columns of [`DomainRow`], after `SELECT` or `RETURNING`.
macro_rules! domain_columns {
    () => {
        "hostname, status, is_primary, \
         to_json(verified_at) #>> '{}' AS verified_at, \
         to_json(last_checked_at) #>> '{}' AS last_checked_at, \
         check_error, verification_token"
    };
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Domain {
    #[schema(example = "lms.hps.edu.pk")]
    pub hostname: String,
    /// `pending_verification`, `active` (served) or `misconfigured` (its
    /// ownership record disappeared; not served until it is back).
    pub status: String,
    /// Used for links in emails and sign-in redirects.
    pub is_primary: bool,
    pub verified_at: Option<String>,
    pub last_checked_at: Option<String>,
    /// Why the last check failed.
    pub check_error: Option<String>,
    /// Records to create at the organisation's DNS provider.
    pub dns_records: Vec<DnsRecord>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DnsRecord {
    /// `TXT` or `CNAME`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub name: String,
    pub value: String,
    /// `ownership` (TXT) or `routing` (CNAME; an apex domain uses the
    /// provider's ALIAS/ANAME record instead).
    pub purpose: &'static str,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddDomainBody {
    #[schema(example = "lms.hps.edu.pk")]
    pub hostname: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateDomainBody {
    /// Make this the primary domain; `false` goes back to the platform address.
    pub is_primary: bool,
}

#[derive(sqlx::FromRow)]
struct DomainRow {
    hostname: String,
    status: String,
    is_primary: bool,
    verified_at: Option<String>,
    last_checked_at: Option<String>,
    check_error: Option<String>,
    verification_token: String,
}

impl DomainRow {
    fn into_domain(self, cname_target: &str) -> Domain {
        let dns_records = vec![
            DnsRecord {
                kind: "TXT",
                name: mlms_domains::record_name(&self.hostname),
                value: self.verification_token,
                purpose: "ownership",
            },
            DnsRecord {
                kind: "CNAME",
                name: self.hostname.clone(),
                value: cname_target.to_owned(),
                purpose: "routing",
            },
        ];
        Domain {
            hostname: self.hostname,
            status: self.status,
            is_primary: self.is_primary,
            verified_at: self.verified_at,
            last_checked_at: self.last_checked_at,
            check_error: self.check_error,
            dns_records,
        }
    }
}

pub(crate) fn tenant_id(access: &Access) -> Uuid {
    Uuid::from_bytes(
        *access
            .user
            .tenant
            .record
            .context
            .tenant_id
            .as_uuid()
            .as_bytes(),
    )
}

fn require_manage(access: &Access) -> Result<(), ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)
}

/// A hostname the organisation can add: a valid domain name outside the
/// platform domain, without scheme, port or path.
fn custom_hostname(input: &str, platform_domain: &str) -> Result<String, ApiError> {
    let input = input.trim();
    let plain = !input.contains(|c: char| c == ':' || c == '/' || c.is_whitespace());
    match classify_host(input, platform_domain) {
        Some(TenantHost::Custom { hostname }) if plain => Ok(hostname),
        _ => Err(ApiError::Unprocessable(
            "hostname must be a domain name such as lms.hps.edu.pk, without https:// or a path, \
             and not an address of the platform itself"
                .into(),
        )),
    }
}

async fn find(control: &PgPool, tenant: Uuid, hostname: &str) -> Result<DomainRow, ApiError> {
    sqlx::query_as(concat!(
        "SELECT ",
        domain_columns!(),
        " FROM domains WHERE hostname = $1 AND tenant_id = $2"
    ))
    .bind(hostname.trim().to_ascii_lowercase())
    .bind(tenant)
    .fetch_optional(control)
    .await?
    .ok_or_else(|| ApiError::NotFound("Domain not found".into()))
}

async fn audit_domain(
    access: &Access,
    action: &str,
    hostname: &str,
    details: serde_json::Value,
) -> Result<(), ApiError> {
    // Domains are in the control database, so this is a separate transaction.
    let mut tx = access.db().begin().await?;
    audit::record(
        &mut tx,
        access.user_id(),
        action,
        "domain",
        hostname,
        details,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

#[utoipa::path(
    get,
    path = "/v1/domains",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The organisation's custom domains, primary first", body = Vec<Domain>),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn list_domains(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<Vec<Domain>>, ApiError> {
    require_manage(&access)?;
    let rows: Vec<DomainRow> = sqlx::query_as(concat!(
        "SELECT ",
        domain_columns!(),
        " FROM domains WHERE tenant_id = $1 ORDER BY is_primary DESC, created_at, hostname"
    ))
    .bind(tenant_id(&access))
    .fetch_all(&state.control)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| row.into_domain(&state.domains.cname_target))
            .collect(),
    ))
}

/// Adds a hostname awaiting verification, with the DNS records to create.
#[utoipa::path(
    post,
    path = "/v1/domains",
    tag = "administration",
    security(("bearer" = [])),
    request_body = AddDomainBody,
    responses(
        (status = 201, description = "Added; create the DNS records, then verify", body = Domain),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 409, description = "Already added here, or verified by another organisation", body = ProblemDetails),
        (status = 422, description = "Not a usable hostname, or the domain limit is reached", body = ProblemDetails)
    )
)]
async fn add_domain(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<AddDomainBody>,
) -> Result<(StatusCode, Json<Domain>), ApiError> {
    require_manage(&access)?;
    let hostname = custom_hostname(&body.hostname, &state.platform_domain)?;
    let tenant = tenant_id(&access);

    let mut tx = state.control.begin().await?;
    // Serialise adds per organisation so the limit holds.
    sqlx::query("SELECT 1 FROM organizations WHERE id = $1 FOR UPDATE")
        .bind(tenant)
        .execute(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM domains WHERE tenant_id = $1")
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await?;
    if count >= state.domains.max_per_organization {
        return Err(ApiError::Unprocessable(format!(
            "An organisation can have up to {} custom domains",
            state.domains.max_per_organization
        )));
    }

    sqlx::query(
        "DELETE FROM domains WHERE hostname = $1 AND tenant_id <> $2 \
         AND status IN ('pending_verification', 'misconfigured')",
    )
    .bind(&hostname)
    .bind(tenant)
    .execute(&mut *tx)
    .await?;
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT tenant_id FROM domains WHERE hostname = $1")
            .bind(&hostname)
            .fetch_optional(&mut *tx)
            .await?;
    match owner {
        Some(owner) if owner == tenant => {
            return Err(ApiError::Conflict("This domain is already added".into()));
        }
        Some(_) => {
            return Err(ApiError::Conflict(
                "This domain is verified by another organisation".into(),
            ));
        }
        None => {}
    }

    let inserted = sqlx::query_as::<_, DomainRow>(concat!(
        "INSERT INTO domains (hostname, tenant_id, verification_token) VALUES ($1, $2, $3) \
         RETURNING ",
        domain_columns!()
    ))
    .bind(&hostname)
    .bind(tenant)
    .bind(mlms_domains::new_token())
    .fetch_one(&mut *tx)
    .await;
    let row = match inserted {
        Err(sqlx::Error::Database(err)) if err.is_unique_violation() => {
            return Err(ApiError::Conflict(
                "This domain was just added elsewhere".into(),
            ));
        }
        other => other?,
    };
    tx.commit().await?;

    audit_domain(&access, "domain.added", &hostname, json!({})).await?;
    Ok((
        StatusCode::CREATED,
        Json(row.into_domain(&state.domains.cname_target)),
    ))
}

/// Looks up the ownership record now; a match starts serving the domain.
#[utoipa::path(
    post,
    path = "/v1/domains/{hostname}/verify",
    tag = "administration",
    security(("bearer" = [])),
    params(("hostname" = String, Path, description = "The domain")),
    responses(
        (status = 200, description = "Verified and served", body = Domain),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such domain in this organisation", body = ProblemDetails),
        (status = 422, description = "The TXT record is missing or wrong; the detail says which", body = ProblemDetails)
    )
)]
async fn verify_domain(
    State(state): State<AppState>,
    access: Access,
    Path(hostname): Path<String>,
) -> Result<Json<Domain>, ApiError> {
    require_manage(&access)?;
    let tenant = tenant_id(&access);
    let row = find(&state.control, tenant, &hostname).await?;

    if let Err(err) = state
        .verifier
        .check(&row.hostname, &row.verification_token)
        .await
    {
        sqlx::query(
            "UPDATE domains SET last_checked_at = now(), check_error = $3 \
             WHERE hostname = $1 AND tenant_id = $2",
        )
        .bind(&row.hostname)
        .bind(tenant)
        .bind(err.to_string())
        .execute(&state.control)
        .await?;
        return Err(ApiError::Unprocessable(err.to_string()));
    }

    let verified: DomainRow = sqlx::query_as(concat!(
        "UPDATE domains SET status = 'active', verified_at = coalesce(verified_at, now()), \
         last_checked_at = now(), check_error = NULL, failed_checks = 0 \
         WHERE hostname = $1 AND tenant_id = $2 RETURNING ",
        domain_columns!()
    ))
    .bind(&row.hostname)
    .bind(tenant)
    .fetch_one(&state.control)
    .await?;
    if row.status != "active" {
        audit_domain(
            &access,
            "domain.verified",
            &row.hostname,
            json!({ "previous_status": row.status }),
        )
        .await?;
    }
    Ok(Json(verified.into_domain(&state.domains.cname_target)))
}

#[utoipa::path(
    patch,
    path = "/v1/domains/{hostname}",
    tag = "administration",
    security(("bearer" = [])),
    params(("hostname" = String, Path, description = "The domain")),
    request_body = UpdateDomainBody,
    responses(
        (status = 200, description = "Updated", body = Domain),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such domain in this organisation", body = ProblemDetails),
        (status = 409, description = "Only an active domain can be primary", body = ProblemDetails)
    )
)]
async fn update_domain(
    State(state): State<AppState>,
    access: Access,
    Path(hostname): Path<String>,
    Json(body): Json<UpdateDomainBody>,
) -> Result<Json<Domain>, ApiError> {
    require_manage(&access)?;
    let tenant = tenant_id(&access);
    let hostname = hostname.trim().to_ascii_lowercase();

    let mut tx = state.control.begin().await?;
    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM domains WHERE tenant_id = $1 AND hostname = $2 FOR UPDATE",
    )
    .bind(tenant)
    .bind(&hostname)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(status) = status else {
        return Err(ApiError::NotFound("Domain not found".into()));
    };
    if body.is_primary && status != "active" {
        return Err(ApiError::Conflict(
            "Only a verified, active domain can be the primary domain".into(),
        ));
    }
    if body.is_primary {
        sqlx::query(
            "UPDATE domains SET is_primary = false \
             WHERE tenant_id = $1 AND hostname <> $2 AND is_primary",
        )
        .bind(tenant)
        .bind(&hostname)
        .execute(&mut *tx)
        .await?;
    }
    let row: DomainRow = sqlx::query_as(concat!(
        "UPDATE domains SET is_primary = $3 WHERE tenant_id = $1 AND hostname = $2 RETURNING ",
        domain_columns!()
    ))
    .bind(tenant)
    .bind(&hostname)
    .bind(body.is_primary)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    audit_domain(
        &access,
        "domain.primary_changed",
        &hostname,
        json!({ "is_primary": body.is_primary }),
    )
    .await?;
    Ok(Json(row.into_domain(&state.domains.cname_target)))
}

#[utoipa::path(
    delete,
    path = "/v1/domains/{hostname}",
    tag = "administration",
    security(("bearer" = [])),
    params(("hostname" = String, Path, description = "The domain")),
    responses(
        (status = 204, description = "Removed; the domain is no longer served"),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such domain in this organisation", body = ProblemDetails)
    )
)]
async fn delete_domain(
    State(state): State<AppState>,
    access: Access,
    Path(hostname): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_manage(&access)?;
    let hostname = hostname.trim().to_ascii_lowercase();
    let deleted = sqlx::query("DELETE FROM domains WHERE hostname = $1 AND tenant_id = $2")
        .bind(&hostname)
        .bind(tenant_id(&access))
        .execute(&state.control)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound("Domain not found".into()));
    }
    state.registry.forget_custom_domain(&hostname).await;
    if let Some(events) = &state.events {
        events.publish_domain_changed(&hostname).await;
    }
    audit_domain(&access, "domain.removed", &hostname, json!({})).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORM: &str = "modernlms.app";

    #[test]
    fn accepts_plain_domain_names() {
        for (input, expected) in [
            ("lms.hps.edu.pk", "lms.hps.edu.pk"),
            (" LMS.HPS.edu.pk. ", "lms.hps.edu.pk"),
            ("hps.com", "hps.com"),
        ] {
            assert_eq!(
                custom_hostname(input, PLATFORM).ok().as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn rejects_urls_ports_ips_and_platform_addresses() {
        for input in [
            "https://lms.hps.edu.pk",
            "lms.hps.edu.pk/login",
            "lms.hps.edu.pk:443",
            "lms hps.com",
            "localhost",
            "127.0.0.1",
            "modernlms.app",
            "hps.modernlms.app",
            "custom.modernlms.app",
            "",
        ] {
            assert!(custom_hostname(input, PLATFORM).is_err(), "{input}");
        }
    }
}
