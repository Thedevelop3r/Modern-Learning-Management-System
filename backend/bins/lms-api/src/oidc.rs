//! Per-organisation OpenID Connect (OIDC) single sign-on (Google Workspace,
//! Microsoft 365, or any standards-compliant OIDC provider). Local password
//! sign-in (`/v1/auth/login`) always remains available alongside OIDC.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::sessions::{self, TokenResponse};
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_oidc_settings, update_oidc_settings))
        .routes(routes!(public_oidc_config))
        .routes(routes!(start_oidc_login))
        .routes(routes!(oidc_callback))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OidcSettings {
    pub enabled: bool,
    pub display_name: String,
    pub issuer_url: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub has_client_secret: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateOidcSettingsBody {
    pub enabled: bool,
    pub display_name: String,
    pub issuer_url: String,
    pub client_id: String,
    /// Leave omitted/empty to keep the existing stored client secret.
    pub client_secret: Option<String>,
    pub redirect_uri: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PublicOidcConfig {
    pub enabled: bool,
    pub display_name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OidcStartResponse {
    pub authorization_url: String,
    pub state: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct OidcCallbackBody {
    pub code: String,
    pub state: String,
}

#[derive(Debug, Deserialize)]
struct DiscoveryDocument {
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: String,
}

#[derive(Debug, Deserialize)]
struct OidcTokenResponse {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct OidcUserInfo {
    email: Option<String>,
    email_verified: Option<bool>,
}

fn validate_https_url(raw: &str, field: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://localhost") {
        return Err(ApiError::Unprocessable(format!(
            "{field} must be an https:// URL"
        )));
    }
    Ok(trimmed.to_owned())
}

fn discovery_url(issuer_url: &str) -> String {
    format!(
        "{}/.well-known/openid-configuration",
        issuer_url.trim_end_matches('/')
    )
}

fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn random_urlsafe_token() -> String {
    let bytes: [u8; 32] = rand::random();
    URL_SAFE_NO_PAD.encode(bytes)
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

#[utoipa::path(
    get,
    path = "/v1/settings/oidc",
    tag = "auth",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Current OIDC SSO configuration", body = OidcSettings),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn get_oidc_settings(access: Access) -> Result<Json<OidcSettings>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let row: (bool, String, String, String, String, String) = sqlx::query_as(
        "SELECT enabled, display_name, issuer_url, client_id, client_secret, redirect_uri \
         FROM oidc_providers WHERE singleton",
    )
    .fetch_one(access.db())
    .await?;
    Ok(Json(OidcSettings {
        enabled: row.0,
        display_name: row.1,
        issuer_url: row.2,
        client_id: row.3,
        has_client_secret: !row.4.is_empty(),
        redirect_uri: row.5,
    }))
}

#[utoipa::path(
    put,
    path = "/v1/settings/oidc",
    tag = "auth",
    security(("bearer" = [])),
    request_body = UpdateOidcSettingsBody,
    responses(
        (status = 200, description = "Updated OIDC SSO configuration", body = OidcSettings),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid OIDC settings", body = ProblemDetails)
    )
)]
async fn update_oidc_settings(
    access: Access,
    Json(body): Json<UpdateOidcSettingsBody>,
) -> Result<Json<OidcSettings>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let display_name = body.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 80 {
        return Err(ApiError::Unprocessable(
            "display_name must be 1–80 characters".into(),
        ));
    }
    let issuer_url = if body.enabled || !body.issuer_url.trim().is_empty() {
        validate_https_url(&body.issuer_url, "issuer_url")?
    } else {
        String::new()
    };
    let redirect_uri = if body.enabled || !body.redirect_uri.trim().is_empty() {
        validate_https_url(&body.redirect_uri, "redirect_uri")?
    } else {
        String::new()
    };
    let client_id = body.client_id.trim().to_owned();
    if body.enabled && client_id.is_empty() {
        return Err(ApiError::Unprocessable(
            "client_id is required when OIDC is enabled".into(),
        ));
    }

    let mut tx = access.db().begin().await?;
    let existing_secret: String =
        sqlx::query_scalar("SELECT client_secret FROM oidc_providers WHERE singleton")
            .fetch_one(&mut *tx)
            .await?;
    let next_secret = match body.client_secret.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s.to_owned(),
        _ => existing_secret,
    };
    if body.enabled && next_secret.is_empty() {
        return Err(ApiError::Unprocessable(
            "client_secret is required when OIDC is enabled".into(),
        ));
    }

    sqlx::query(
        "UPDATE oidc_providers \
         SET enabled = $1, display_name = $2, issuer_url = $3, client_id = $4, \
             client_secret = $5, redirect_uri = $6, updated_at = now() \
         WHERE singleton",
    )
    .bind(body.enabled)
    .bind(display_name)
    .bind(&issuer_url)
    .bind(&client_id)
    .bind(&next_secret)
    .bind(&redirect_uri)
    .execute(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "oidc_settings.updated",
        "oidc_provider",
        "singleton",
        json!({ "enabled": body.enabled, "issuer_url": issuer_url, "client_id": client_id }),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(OidcSettings {
        enabled: body.enabled,
        display_name: display_name.to_owned(),
        issuer_url,
        client_id,
        redirect_uri,
        has_client_secret: !next_secret.is_empty(),
    }))
}

#[utoipa::path(
    get,
    path = "/v1/auth/oidc/config",
    tag = "auth",
    responses(
        (status = 200, description = "Whether OIDC SSO is enabled for this tenant", body = PublicOidcConfig)
    )
)]
async fn public_oidc_config(tenant: Tenant) -> Result<Json<PublicOidcConfig>, ApiError> {
    let (enabled, display_name): (bool, String) = sqlx::query_as(
        "SELECT enabled, display_name FROM oidc_providers WHERE singleton",
    )
    .fetch_one(&tenant.db)
    .await?;
    Ok(Json(PublicOidcConfig {
        enabled,
        display_name,
    }))
}

#[utoipa::path(
    post,
    path = "/v1/auth/oidc/start",
    tag = "auth",
    responses(
        (status = 200, description = "Authorization URL and CSRF state token", body = OidcStartResponse),
        (status = 404, description = "OIDC SSO is not enabled", body = ProblemDetails)
    )
)]
async fn start_oidc_login(tenant: Tenant) -> Result<Json<OidcStartResponse>, ApiError> {
    let (enabled, issuer_url, client_id, redirect_uri): (bool, String, String, String) =
        sqlx::query_as(
            "SELECT enabled, issuer_url, client_id, redirect_uri \
             FROM oidc_providers WHERE singleton",
        )
        .fetch_one(&tenant.db)
        .await?;
    if !enabled {
        return Err(ApiError::NotFound(
            "OIDC SSO is not enabled for this organisation".into(),
        ));
    }

    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("{err}")))?;
    let doc: DiscoveryDocument = http
        .get(discovery_url(&issuer_url))
        .send()
        .await
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("OIDC discovery failed: {err}")))?
        .error_for_status()
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("OIDC discovery HTTP error: {err}")))?
        .json()
        .await
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("invalid OIDC discovery JSON: {err}")))?;

    let state = random_urlsafe_token();
    let nonce = random_urlsafe_token();
    let code_verifier = random_urlsafe_token();
    let code_challenge = pkce_challenge(&code_verifier);

    sqlx::query(
        "INSERT INTO oidc_states (state, nonce, code_verifier, expires_at) \
         VALUES ($1, $2, $3, now() + interval '10 minutes')",
    )
    .bind(&state)
    .bind(&nonce)
    .bind(&code_verifier)
    .execute(&tenant.db)
    .await?;

    let authorization_url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&scope=openid%20email%20profile&state={}&nonce={}&code_challenge={}&code_challenge_method=S256",
        doc.authorization_endpoint,
        percent_encode(&client_id),
        percent_encode(&redirect_uri),
        percent_encode(&state),
        percent_encode(&nonce),
        percent_encode(&code_challenge),
    );

    Ok(Json(OidcStartResponse {
        authorization_url,
        state,
    }))
}

#[utoipa::path(
    post,
    path = "/v1/auth/oidc/callback",
    tag = "auth",
    request_body = OidcCallbackBody,
    responses(
        (status = 200, description = "Signed in via OIDC", body = TokenResponse),
        (status = 401, description = "Invalid/expired state or unmatched user email", body = ProblemDetails),
        (status = 403, description = "Account is suspended", body = ProblemDetails)
    )
)]
async fn oidc_callback(
    State(state): State<AppState>,
    tenant: Tenant,
    headers: HeaderMap,
    Json(body): Json<OidcCallbackBody>,
) -> Result<Json<TokenResponse>, ApiError> {
    let consumed: Option<String> = sqlx::query_scalar(
        "DELETE FROM oidc_states WHERE state = $1 AND expires_at > now() RETURNING code_verifier",
    )
    .bind(&body.state)
    .fetch_optional(&tenant.db)
    .await?;
    let Some(code_verifier) = consumed else {
        return Err(ApiError::Unauthorized);
    };

    let (enabled, issuer_url, client_id, client_secret, redirect_uri): (
        bool,
        String,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT enabled, issuer_url, client_id, client_secret, redirect_uri \
         FROM oidc_providers WHERE singleton",
    )
    .fetch_one(&tenant.db)
    .await?;
    if !enabled {
        return Err(ApiError::Unauthorized);
    }

    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("{err}")))?;
    let doc: DiscoveryDocument = http
        .get(discovery_url(&issuer_url))
        .send()
        .await
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("OIDC discovery failed: {err}")))?
        .error_for_status()
        .map_err(|_| ApiError::Unauthorized)?
        .json()
        .await
        .map_err(|_| ApiError::Unauthorized)?;

    let form_body = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&client_secret={}&code_verifier={}",
        percent_encode(&body.code),
        percent_encode(&redirect_uri),
        percent_encode(&client_id),
        percent_encode(&client_secret),
        percent_encode(&code_verifier),
    );
    let tokens: OidcTokenResponse = http
        .post(&doc.token_endpoint)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(form_body)
        .send()
        .await
        .map_err(|_| ApiError::Unauthorized)?
        .error_for_status()
        .map_err(|_| ApiError::Unauthorized)?
        .json()
        .await
        .map_err(|_| ApiError::Unauthorized)?;

    let userinfo: OidcUserInfo = http
        .get(&doc.userinfo_endpoint)
        .bearer_auth(&tokens.access_token)
        .send()
        .await
        .map_err(|_| ApiError::Unauthorized)?
        .error_for_status()
        .map_err(|_| ApiError::Unauthorized)?
        .json()
        .await
        .map_err(|_| ApiError::Unauthorized)?;

    if userinfo.email_verified == Some(false) {
        return Err(ApiError::Unauthorized);
    }
    let Some(email) = userinfo.email.as_deref().map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty()) else {
        return Err(ApiError::Unauthorized);
    };

    let user: Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT id, status, must_change_password FROM users WHERE lower(email) = $1",
    )
    .bind(&email)
    .fetch_optional(&tenant.db)
    .await?;
    let Some((user_id, status, must_change_password)) = user else {
        return Err(ApiError::Unauthorized);
    };
    if status != "active" {
        return Err(ApiError::Forbidden("This account is suspended".into()));
    }

    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok());
    let response =
        sessions::start(&state, &tenant, user_id, must_change_password, user_agent).await?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_discovery_url_and_pkce_challenge() {
        assert_eq!(
            discovery_url("https://accounts.google.com/"),
            "https://accounts.google.com/.well-known/openid-configuration"
        );
        // RFC 7636 Appendix B test vector
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn validates_https_urls() {
        assert!(validate_https_url("https://accounts.google.com", "issuer_url").is_ok());
        assert!(validate_https_url("http://evil.example.com", "issuer_url").is_err());
    }
}
