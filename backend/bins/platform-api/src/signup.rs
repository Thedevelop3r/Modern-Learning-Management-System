//! Self-serve organisation signup (PLAN.md §5).
//!
//! A signup creates the organisation (status `pending_verification`) and
//! emails its first admin a verification link. Following the link queues the
//! provisioning job (status `provisioning`); the provisioner then allocates
//! the tenant database and bucket and creates the admin account. An
//! unverified signup releases its address when the link expires.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_auth::{RefreshToken, refresh_token_hash};
use mlms_core::new_id;
use mlms_http_common::rate_limit::ClientIp;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use mlms_fakemail::CreatedVia;

use crate::AppState;

/// Locales bundled with the app (PLAN.md §4). Tenants can add translations later.
const SUPPORTED_LOCALES: &[&str] = &["en", "ar", "ur", "fa", "ps", "bn", "hi", "fr", "tr"];
/// Countries blocked at signup until a suitable data region exists (PLAN.md §8).
const BLOCKED_COUNTRIES: &[&str] = &["RU"];
const MIN_PASSWORD_CHARS: usize = 12;
const MAX_PASSWORD_CHARS: usize = 128;
const INVALID_LINK: &str = "This verification link is invalid or has expired";
const SIZE_BANDS: &[&str] = &["1-100", "101-500", "501-2000", "2000+"];
/// Version stamps of the documents a signup must accept. Bumping either
/// string requires re-acceptance on the next signup (existing organisations
/// are unaffected; only new signups check this).
pub const TERMS_VERSION: &str = "2026-09-27";
pub const DPA_VERSION: &str = "2026-09-27";

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(signup))
        .routes(routes!(verify_email))
        .routes(routes!(resend_verification))
        .routes(routes!(organization_status))
        .routes(routes!(slug_availability))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OrganizationKind {
    School,
    College,
    University,
}

impl OrganizationKind {
    fn as_str(self) -> &'static str {
        match self {
            OrganizationKind::School => "school",
            OrganizationKind::College => "college",
            OrganizationKind::University => "university",
        }
    }
}

/// Signup payload. Not `Debug`: it contains the admin's password.
#[derive(Deserialize, ToSchema)]
pub struct SignupRequest {
    pub organization: OrganizationInput,
    pub admin: AdminInput,
    /// Must be `true`: the admin accepts the Terms of Service on behalf of
    /// the organisation.
    pub accept_terms: bool,
    /// Must be `true`: the admin accepts the Data Processing Addendum.
    pub accept_dpa: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct OrganizationInput {
    /// Display name, e.g. "High Physics School".
    #[schema(example = "High Physics School")]
    pub name: String,
    /// Subdomain: `hps` serves the organisation at `hps.modernlms.app`.
    #[schema(example = "hps")]
    pub slug: String,
    pub kind: OrganizationKind,
    /// ISO 3166-1 alpha-2 country code.
    #[schema(example = "PK")]
    pub country_code: String,
    /// IANA time zone.
    #[schema(example = "Asia/Karachi")]
    pub timezone: String,
    /// One of the bundled locales: `en`, `ar`, `ur`.
    #[schema(example = "en")]
    pub default_locale: String,
    /// Rough headcount band, one of: `1-100`, `101-500`, `501-2000`, `2000+`.
    #[schema(example = "101-500")]
    pub size_band: String,
    /// General contact number for the organisation (front office, not the
    /// admin's personal number).
    #[schema(example = "+92-42-1234567")]
    pub contact_phone: String,
}

#[derive(Deserialize, ToSchema)]
pub struct AdminInput {
    #[schema(example = "Sara Khan")]
    pub display_name: String,
    /// Required unless `use_fake_email` is set.
    #[schema(example = "sara.khan@hps.edu.pk")]
    #[serde(default)]
    pub email: String,
    /// Development only: make up a fake inbox for the administrator instead
    /// of using `email`. The verification link is delivered there, and the
    /// response carries the inbox's address and password (shown once).
    /// Refused when fake email isn't available on this deployment.
    #[serde(default)]
    pub use_fake_email: bool,
    #[schema(format = Password, min_length = 12, max_length = 128)]
    pub password: String,
}

/// Not `Debug`: `fake_mailbox` carries a password.
#[derive(Serialize, ToSchema)]
pub struct SignupResponse {
    pub organization_id: Uuid,
    pub slug: String,
    /// `pending_verification` after signup, `provisioning` once verified.
    pub status: String,
    /// Address of the new workspace.
    pub url: String,
    /// The administrator's made-up fake inbox, when `admin.use_fake_email`
    /// was set: where the verification link went. Only ever in the signup
    /// response itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fake_mailbox: Option<mlms_fakemail::NewFakeMailbox>,
}

/// Not `Debug`: the token proves ownership of the admin's address.
#[derive(Deserialize, ToSchema)]
pub struct VerifyEmailRequest {
    /// The `token` parameter of the emailed link.
    pub token: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ResendVerificationRequest {
    #[schema(example = "hps")]
    pub slug: String,
    #[schema(example = "sara.khan@hps.edu.pk")]
    pub email: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrganizationStatus {
    pub slug: String,
    /// `pending_verification`, `provisioning`, `active`, `suspended` or `failed`.
    pub status: String,
}

/// Signup input after validation and normalisation.
#[derive(PartialEq, Eq)]
struct ValidSignup {
    name: String,
    slug: String,
    kind: OrganizationKind,
    country_code: String,
    timezone: String,
    default_locale: String,
    size_band: String,
    contact_phone: String,
    admin_display_name: String,
    /// Empty when `use_fake_email`: the fake inbox's address replaces it.
    admin_email: String,
    admin_password: String,
    use_fake_email: bool,
}

/// Creates an organisation and emails its admin a verification link.
#[utoipa::path(
    post,
    path = "/v1/signup",
    tag = "signup",
    request_body = SignupRequest,
    responses(
        (status = 202, description = "Signup accepted; a verification link was sent to the admin", body = SignupResponse),
        (status = 409, description = "The organisation address is taken", body = ProblemDetails),
        (status = 422, description = "Invalid input", body = ProblemDetails),
        (status = 429, description = "Too many signup requests from this network", body = ProblemDetails)
    )
)]
async fn signup(
    State(state): State<AppState>,
    client_ip: ClientIp,
    Json(request): Json<SignupRequest>,
) -> Result<(StatusCode, Json<SignupResponse>), ApiError> {
    state.limiter.check(client_ip).await?;
    let ValidSignup {
        name,
        slug,
        kind,
        country_code,
        timezone,
        default_locale,
        size_band,
        contact_phone,
        admin_display_name,
        mut admin_email,
        admin_password,
        use_fake_email,
    } = validate(request)?;
    if use_fake_email && state.fake_mail.is_none() {
        return Err(ApiError::Unprocessable(
            "Fake email isn't available on this deployment; enter a real address".into(),
        ));
    }

    // Argon2 is deliberately expensive; keep it off the async executor.
    let password_hash =
        tokio::task::spawn_blocking(move || mlms_auth::hash_password(&admin_password))
            .await
            .map_err(anyhow::Error::from)?
            .map_err(anyhow::Error::from)?;

    let organization_id = new_id();
    // Same shape as a refresh token: 256 random bits, stored only as a hash.
    let token = RefreshToken::generate();
    let mut tx = state.pool.begin().await?;

    // An unverified signup whose link has expired gives up its address.
    sqlx::query(
        "DELETE FROM organizations o USING signup_verifications v \
         WHERE v.tenant_id = o.id AND o.slug = $1 \
           AND o.status = 'pending_verification' AND v.expires_at <= now()",
    )
    .bind(&slug)
    .execute(&mut *tx)
    .await?;

    let inserted = sqlx::query(
        "INSERT INTO organizations \
         (id, slug, name, kind, country_code, timezone, default_locale, \
          size_band, contact_phone, terms_version, terms_accepted_at, dpa_version, dpa_accepted_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now(), $11, now())",
    )
    .bind(organization_id)
    .bind(&slug)
    .bind(&name)
    .bind(kind.as_str())
    .bind(&country_code)
    .bind(&timezone)
    .bind(&default_locale)
    .bind(&size_band)
    .bind(&contact_phone)
    .bind(TERMS_VERSION)
    .bind(DPA_VERSION)
    .execute(&mut *tx)
    .await;

    if let Err(sqlx::Error::Database(db_err)) = &inserted
        && db_err.is_unique_violation()
    {
        return Err(ApiError::Conflict(
            "This organisation address is already taken".into(),
        ));
    }
    inserted?;

    // Made inside this transaction, so a signup that fails leaves no inbox.
    let fake_mailbox = match (&state.fake_mail, use_fake_email) {
        (Some(fake), true) => {
            let created = fake
                .create_mailbox(&mut tx, &admin_display_name, CreatedVia::OrgSignup)
                .await
                .map_err(anyhow::Error::from)?;
            admin_email = created.address.clone();
            Some(created)
        }
        _ => None,
    };

    let payload = json!({
        "admin": {
            "display_name": admin_display_name,
            "email": admin_email,
            "password_hash": password_hash,
        }
    });
    sqlx::query(
        "INSERT INTO signup_verifications (tenant_id, email, token_hash, payload, expires_at) \
         VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5))",
    )
    .bind(organization_id)
    .bind(&admin_email)
    .bind(token.hash())
    .bind(sqlx::types::Json(payload))
    .bind(state.signup.verification_ttl_secs as f64)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    tracing::info!(%organization_id, %slug, "organisation signup accepted");

    let url = workspace_url(&slug, &state.platform_domain);
    send_verification(
        &state,
        &admin_email,
        &admin_display_name,
        &name,
        &url,
        &token,
    )
    .await;

    Ok((
        StatusCode::ACCEPTED,
        Json(SignupResponse {
            organization_id,
            url,
            slug,
            status: "pending_verification".to_owned(),
            fake_mailbox,
        }),
    ))
}

/// Confirms the admin's address and queues provisioning of the workspace.
#[utoipa::path(
    post,
    path = "/v1/signup/verify",
    tag = "signup",
    request_body = VerifyEmailRequest,
    responses(
        (status = 200, description = "Address verified; the workspace is being provisioned", body = SignupResponse),
        (status = 422, description = "The link is invalid, already used or expired", body = ProblemDetails),
        (status = 429, description = "Too many signup requests from this network", body = ProblemDetails)
    )
)]
async fn verify_email(
    State(state): State<AppState>,
    client_ip: ClientIp,
    Json(request): Json<VerifyEmailRequest>,
) -> Result<Json<SignupResponse>, ApiError> {
    state.limiter.check(client_ip).await?;
    let token = request.token.trim();
    if token.is_empty() || token.len() > 128 {
        return Err(ApiError::Unprocessable(INVALID_LINK.into()));
    }

    let mut tx = state.pool.begin().await?;
    let verification: Option<(Uuid, sqlx::types::Json<serde_json::Value>)> = sqlx::query_as(
        "DELETE FROM signup_verifications WHERE token_hash = $1 AND expires_at > now() \
         RETURNING tenant_id, payload",
    )
    .bind(refresh_token_hash(token))
    .fetch_optional(&mut *tx)
    .await?;
    let Some((organization_id, payload)) = verification else {
        return Err(ApiError::Unprocessable(INVALID_LINK.into()));
    };

    let slug: Option<String> = sqlx::query_scalar(
        "UPDATE organizations SET status = 'provisioning', updated_at = now() \
         WHERE id = $1 AND status = 'pending_verification' RETURNING slug",
    )
    .bind(organization_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(slug) = slug else {
        return Err(ApiError::Unprocessable(INVALID_LINK.into()));
    };

    sqlx::query(
        "INSERT INTO provisioning_jobs (id, tenant_id, kind, payload) VALUES ($1, $2, 'provision', $3)",
    )
    .bind(new_id())
    .bind(organization_id)
    .bind(payload)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(%organization_id, %slug, "signup email verified; provisioning queued");

    Ok(Json(SignupResponse {
        organization_id,
        url: workspace_url(&slug, &state.platform_domain),
        slug,
        status: "provisioning".to_owned(),
        fake_mailbox: None,
    }))
}

/// Sends a new verification link, replacing the previous one.
///
/// Always answers 202, so the endpoint doesn't reveal which signups exist.
/// Nothing is sent unless the slug and email match an unverified signup, the
/// last email is older than the resend interval and the send limit isn't
/// reached.
#[utoipa::path(
    post,
    path = "/v1/signup/resend",
    tag = "signup",
    request_body = ResendVerificationRequest,
    responses(
        (status = 202, description = "A new link was sent if the signup is awaiting verification"),
        (status = 429, description = "Too many signup requests from this network", body = ProblemDetails)
    )
)]
async fn resend_verification(
    State(state): State<AppState>,
    client_ip: ClientIp,
    Json(request): Json<ResendVerificationRequest>,
) -> Result<StatusCode, ApiError> {
    state.limiter.check(client_ip).await?;
    let slug = request.slug.trim().to_ascii_lowercase();
    let email = request.email.trim().to_ascii_lowercase();
    let token = RefreshToken::generate();

    let resent: Option<(String, Option<String>)> = sqlx::query_as(
        "UPDATE signup_verifications v \
         SET token_hash = $3, expires_at = now() + make_interval(secs => $4), \
             last_sent_at = now(), send_count = v.send_count + 1 \
         FROM organizations o \
         WHERE o.id = v.tenant_id AND o.slug = $1 AND v.email = $2 \
           AND o.status = 'pending_verification' \
           AND v.last_sent_at <= now() - make_interval(secs => $5) \
           AND v.send_count < $6 \
         RETURNING o.name, v.payload #>> '{admin,display_name}'",
    )
    .bind(&slug)
    .bind(&email)
    .bind(token.hash())
    .bind(state.signup.verification_ttl_secs as f64)
    .bind(state.signup.resend_interval_secs as f64)
    .bind(state.signup.max_sends)
    .fetch_optional(&state.pool)
    .await?;

    if let Some((name, display_name)) = resent {
        let url = workspace_url(&slug, &state.platform_domain);
        let display_name = display_name.unwrap_or_default();
        send_verification(&state, &email, &display_name, &name, &url, &token).await;
    }
    Ok(StatusCode::ACCEPTED)
}

/// Emails the verification link. A failure is logged, not returned: the
/// signup is saved and the admin can ask for the link again.
async fn send_verification(
    state: &AppState,
    to: &str,
    display_name: &str,
    organization: &str,
    workspace_url: &str,
    token: &RefreshToken,
) {
    let email = verification_email(
        to,
        display_name,
        organization,
        workspace_url,
        &state.signup.verify_url,
        token.token(),
        state.signup.verification_ttl_secs,
    );
    if let Err(err) = state.mailer.send(email).await {
        tracing::error!("sending signup verification email failed: {err}");
    }
}

fn verification_email(
    to: &str,
    display_name: &str,
    organization: &str,
    workspace_url: &str,
    verify_url: &str,
    token: &str,
    ttl_secs: u64,
) -> Email {
    let separator = if verify_url.contains('?') { '&' } else { '?' };
    let hours = (ttl_secs / 3600).max(1);
    let greeting = if display_name.is_empty() {
        "Hello,".to_owned()
    } else {
        format!("Hello {display_name},")
    };
    Email {
        to: to.to_owned(),
        subject: format!("Confirm your email to create {organization}"),
        text: format!(
            "{greeting}\n\n\
             Confirm your email address to create the {organization} workspace at {workspace_url}:\n\n\
             {verify_url}{separator}token={token}\n\n\
             The link expires in {hours} hours. If you didn't sign up, you can ignore this email.\n"
        ),
    }
}

/// Reports signup and provisioning progress so the signup page can wait for the workspace.
#[utoipa::path(
    get,
    path = "/v1/organizations/{slug}/status",
    tag = "signup",
    params(("slug" = String, Path, description = "Organisation slug")),
    responses(
        (status = 200, description = "Current status", body = OrganizationStatus),
        (status = 404, description = "No such organisation", body = ProblemDetails)
    )
)]
async fn organization_status(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<OrganizationStatus>, ApiError> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM organizations WHERE slug = $1")
            .bind(&slug)
            .fetch_optional(&state.pool)
            .await?;

    status
        .map(|status| Json(OrganizationStatus { slug, status }))
        .ok_or_else(|| ApiError::NotFound("Organisation not found".into()))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct SlugAvailabilityQuery {
    /// The organisation address to check, e.g. `hps`.
    pub slug: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SlugAvailability {
    /// The slug as signup would store it (trimmed, lower-case).
    pub slug: String,
    pub available: bool,
    /// Why it isn't available; absent when it is.
    pub reason: Option<String>,
}

/// Checks an organisation address before signup, so the signup page can
/// say whether it's free as it's typed. Signup itself still decides: this
/// is advice, and two people can race for the same address.
#[utoipa::path(
    get,
    path = "/v1/signup/slug-availability",
    tag = "signup",
    params(SlugAvailabilityQuery),
    responses((status = 200, description = "Whether the address can be used", body = SlugAvailability))
)]
async fn slug_availability(
    State(state): State<AppState>,
    Query(query): Query<SlugAvailabilityQuery>,
) -> Result<Json<SlugAvailability>, ApiError> {
    let slug = query.slug.trim().to_ascii_lowercase();
    if !mlms_tenancy::is_valid_slug(&slug) {
        return Ok(Json(SlugAvailability {
            slug,
            available: false,
            reason: Some(
                "Use 3â€“63 lower-case letters, digits or hyphens, not starting or ending with a \
                 hyphen, and not a reserved name"
                    .into(),
            ),
        }));
    }
    // Taken unless it's only held by an unverified signup whose link has
    // expired -- the same rule `signup` uses to release an address.
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM organizations o WHERE o.slug = $1 AND NOT ( \
           o.status = 'pending_verification' AND EXISTS ( \
             SELECT 1 FROM signup_verifications v \
             WHERE v.tenant_id = o.id AND v.expires_at <= now())))",
    )
    .bind(&slug)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(SlugAvailability {
        slug,
        available: !taken,
        reason: taken.then(|| "This organisation address is already taken".into()),
    }))
}

fn validate(request: SignupRequest) -> Result<ValidSignup, ApiError> {
    let SignupRequest {
        organization: org,
        admin,
        accept_terms,
        accept_dpa,
    } = request;
    let invalid = |msg: &str| Err(ApiError::Unprocessable(msg.to_owned()));

    if !accept_terms {
        return invalid("You must accept the Terms of Service to continue");
    }
    if !accept_dpa {
        return invalid("You must accept the Data Processing Addendum to continue");
    }

    let name = org.name.trim().to_owned();
    if !(2..=200).contains(&name.chars().count()) {
        return invalid("organization.name must be 2â€“200 characters");
    }

    let slug = org.slug.trim().to_ascii_lowercase();
    if !mlms_tenancy::is_valid_slug(&slug) {
        return invalid(
            "organization.slug must be 3â€“63 letters, digits or hyphens, and not a reserved name",
        );
    }

    let country_code = org.country_code.trim().to_ascii_uppercase();
    if country_code.len() != 2 || !country_code.bytes().all(|b| b.is_ascii_uppercase()) {
        return invalid("organization.country_code must be an ISO 3166-1 alpha-2 code");
    }
    if BLOCKED_COUNTRIES.contains(&country_code.as_str()) {
        return invalid("Signups from this country are not currently supported");
    }

    let timezone = org.timezone.trim().to_owned();
    let timezone_ok = (1..=64).contains(&timezone.len())
        && timezone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b));
    if !timezone_ok {
        return invalid("organization.timezone must be an IANA time zone such as Asia/Karachi");
    }

    let default_locale = org.default_locale.trim().to_ascii_lowercase();
    if !SUPPORTED_LOCALES.contains(&default_locale.as_str()) {
        return invalid("organization.default_locale must be one of: en, ar, ur");
    }

    let size_band = org.size_band.trim().to_owned();
    if !SIZE_BANDS.contains(&size_band.as_str()) {
        return invalid("organization.size_band must be one of: 1-100, 101-500, 501-2000, 2000+");
    }

    let contact_phone = org.contact_phone.trim().to_owned();
    let phone_ok = (5..=32).contains(&contact_phone.len())
        && contact_phone
            .bytes()
            .all(|b| b.is_ascii_digit() || b"+-() ".contains(&b));
    if !phone_ok {
        return invalid("organization.contact_phone must be a valid phone number");
    }

    let admin_display_name = admin.display_name.trim().to_owned();
    if !(1..=200).contains(&admin_display_name.chars().count()) {
        return invalid("admin.display_name must be 1â€“200 characters");
    }

    let admin_email = if admin.use_fake_email {
        String::new()
    } else {
        admin.email.trim().to_ascii_lowercase()
    };
    if !admin.use_fake_email && !is_plausible_email(&admin_email) {
        return invalid("admin.email must be a valid email address");
    }

    let password_chars = admin.password.chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&password_chars) {
        return invalid("admin.password must be 12â€“128 characters");
    }

    Ok(ValidSignup {
        name,
        slug,
        kind: org.kind,
        country_code,
        timezone,
        default_locale,
        size_band,
        contact_phone,
        admin_display_name,
        admin_email,
        admin_password: admin.password,
        use_fake_email: admin.use_fake_email,
    })
}

/// Syntax check only; ownership is proven by email verification.
pub(crate) fn is_plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    email.len() <= 254
        && !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !email.chars().any(char::is_whitespace)
}

fn workspace_url(slug: &str, platform_domain: &str) -> String {
    let scheme = if platform_domain.ends_with("localhost") {
        "http"
    } else {
        "https"
    };
    format!("{scheme}://{slug}.{platform_domain}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> SignupRequest {
        SignupRequest {
            organization: OrganizationInput {
                name: "  High Physics School ".into(),
                slug: "HPS".into(),
                kind: OrganizationKind::School,
                country_code: "pk".into(),
                timezone: "Asia/Karachi".into(),
                default_locale: "EN".into(),
                size_band: "101-500".into(),
                contact_phone: "+92-42-1234567".into(),
            },
            admin: AdminInput {
                display_name: "Sara Khan".into(),
                email: " Sara.Khan@HPS.edu.pk ".into(),
                password: "correct horse battery".into(),
                use_fake_email: false,
            },
            accept_terms: true,
            accept_dpa: true,
        }
    }

    fn rejection(request: SignupRequest) -> String {
        match validate(request) {
            Err(ApiError::Unprocessable(detail)) => detail,
            Err(other) => panic!("unexpected error: {other}"),
            Ok(_) => panic!("expected validation to fail"),
        }
    }

    #[test]
    fn normalises_valid_input() {
        let Ok(valid) = validate(request()) else {
            panic!("expected valid signup");
        };
        assert_eq!(valid.name, "High Physics School");
        assert_eq!(valid.slug, "hps");
        assert_eq!(valid.country_code, "PK");
        assert_eq!(valid.default_locale, "en");
        assert_eq!(valid.size_band, "101-500");
        assert_eq!(valid.contact_phone, "+92-42-1234567");
        assert_eq!(valid.admin_email, "sara.khan@hps.edu.pk");
    }

    #[test]
    fn rejects_reserved_or_malformed_slugs() {
        for slug in ["www", "ab", "high_physics", "-hps"] {
            let mut req = request();
            req.organization.slug = slug.into();
            assert!(rejection(req).contains("slug"), "{slug}");
        }
    }

    #[test]
    fn rejects_blocked_countries() {
        let mut req = request();
        req.organization.country_code = "ru".into();
        assert!(rejection(req).contains("country"));
    }

    #[test]
    fn rejects_unsupported_locale() {
        let mut req = request();
        req.organization.default_locale = "fr".into();
        assert!(rejection(req).contains("default_locale"));
    }

    #[test]
    fn rejects_short_passwords() {
        let mut req = request();
        req.admin.password = "short".into();
        assert!(rejection(req).contains("password"));
    }

    #[test]
    fn rejects_invalid_size_bands() {
        let mut req = request();
        req.organization.size_band = "huge".into();
        assert!(rejection(req).contains("size_band"));
    }

    #[test]
    fn rejects_invalid_contact_phones() {
        for phone in ["", "abc", "1"] {
            let mut req = request();
            req.organization.contact_phone = phone.into();
            assert!(rejection(req).contains("contact_phone"), "{phone}");
        }
    }

    #[test]
    fn rejects_signup_without_terms_acceptance() {
        let mut req = request();
        req.accept_terms = false;
        assert!(rejection(req).contains("Terms of Service"));
    }

    #[test]
    fn rejects_signup_without_dpa_acceptance() {
        let mut req = request();
        req.accept_dpa = false;
        assert!(rejection(req).contains("Data Processing Addendum"));
    }

    #[test]
    fn rejects_implausible_emails() {
        for email in ["nope", "a@b", "a@@b.com", "a b@c.com", "@hps.com", "a@.com"] {
            let mut req = request();
            req.admin.email = email.into();
            assert!(rejection(req).contains("email"), "{email}");
        }
    }

    #[test]
    fn builds_workspace_urls() {
        assert_eq!(
            workspace_url("hps", "modernlms.app"),
            "https://hps.modernlms.app"
        );
        assert_eq!(
            workspace_url("hps", "modernlms.localhost"),
            "http://hps.modernlms.localhost"
        );
    }

    #[test]
    fn verification_email_links_the_token() {
        let email = verification_email(
            "sara@hps.edu.pk",
            "Sara Khan",
            "High Physics School",
            "https://hps.modernlms.app",
            "https://modernlms.app/verify-email",
            "abc_123",
            24 * 3600,
        );
        assert_eq!(email.to, "sara@hps.edu.pk");
        assert!(email.subject.contains("High Physics School"));
        assert!(email.text.starts_with("Hello Sara Khan,"));
        assert!(
            email
                .text
                .contains("https://modernlms.app/verify-email?token=abc_123\n")
        );
        assert!(email.text.contains("24 hours"));

        let email = verification_email("a@b.co", "", "X", "u", "https://x.test/v?lang=ur", "t", 60);
        assert!(email.text.starts_with("Hello,"));
        assert!(email.text.contains("https://x.test/v?lang=ur&token=t"));
        assert!(email.text.contains("1 hours"));
    }
}
