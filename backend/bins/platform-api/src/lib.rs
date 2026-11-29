//! `platform-api`: control-plane API for signup, tenant registry and
//! the platform staff console (PLAN.md §4). The library exposes
//! the router so integration tests can drive it without a network listener.

pub mod audit;
pub mod fake_mail;
pub mod internal;
pub mod migrations;
pub mod organizations;
pub mod signup;
pub mod staff;
pub mod staff_auth;
pub mod throttle;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::extract::FromRef;
use axum::response::Html;
use axum::routing::get;
use mlms_auth::{PlatformTokenKeys, TokenKeys};
use mlms_config::{
    HttpSettings, PlatformAuthSettings, RateLimitSettings, Settings, SignupSettings,
};
use mlms_http_common::rate_limit::RateLimiter;
use mlms_mail::Mailer;
use mlms_secrets::SecretBox;
use mlms_tenancy::{TenantEvents, TenantRegistry};
use sqlx::PgPool;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

#[derive(OpenApi)]
#[openapi(info(
    title = "Modern LMS Platform API",
    description = "Signup, tenant registry and the platform staff console"
))]
pub struct ApiDoc;

#[derive(Clone)]
pub struct AppState {
    /// Control database.
    pub pool: PgPool,
    /// Apex domain for tenant subdomains, e.g. `modernlms.app`.
    pub platform_domain: Arc<str>,
    pub mailer: Mailer,
    pub signup: Arc<SignupSettings>,
    /// Signups, verifications and resends per client IP.
    pub limiter: Arc<RateLimiter>,
    pub platform_tokens: Arc<PlatformTokenKeys>,
    /// Lifetime of an unused platform staff refresh token.
    pub platform_refresh_token_ttl_secs: u64,
    /// Platform staff sign-ins and password changes per client IP.
    pub platform_login_limiter: Arc<RateLimiter>,
    pub rate_limits: Arc<RateLimitSettings>,
    /// Resolves organisations to their tenant database pool, for impersonation.
    pub registry: Arc<TenantRegistry>,
    /// Issues tenant access tokens, for impersonation. Same key `lms-api` uses.
    pub tokens: Arc<TokenKeys>,
    /// Shared secret `GET /internal/domains/allowed` requires as defense in
    /// depth (see `domains.internal_token`).
    pub internal_token: Arc<str>,
    /// Publishes tenant status changes so other processes' tenant caches
    /// don't have to wait out their TTL. `None` when NATS isn't reachable at
    /// startup; suspend/reactivate still work, just without that shortcut.
    pub events: Option<TenantEvents>,
    /// Development fake inboxes; `None` unless `Settings::fake_mail_active`.
    /// When set, `mailer` also delivers mail for fake addresses into them.
    pub fake_mail: Option<mlms_fakemail::FakeMail>,
    /// Signs fake inbox sessions, with `fake_mail.jwt_secret`.
    pub fake_mail_tokens: Arc<PlatformTokenKeys>,
    /// Fake inboxes created per client IP.
    pub fake_mail_limiter: Arc<RateLimiter>,
}

impl AppState {
    pub fn new(pool: PgPool, settings: &Settings, mailer: Mailer) -> anyhow::Result<Self> {
        let secrets =
            SecretBox::from_hex(&settings.secrets.encryption_key).context("loading secrets key")?;
        let registry = Arc::new(TenantRegistry::new(
            pool.clone(),
            settings.platform_domain.clone(),
            secrets,
            &settings.tenant_databases,
        ));
        let fake_mail = settings
            .fake_mail_active()
            .then(|| mlms_fakemail::FakeMail::new(pool.clone(), &settings.fake_mail.domain));
        // A fake inbox replying to an organisation's admissions@ reaches its
        // LMS mailbox.
        let mailer = mlms_lmsmail::LmsMail::new(registry.clone(), &settings.platform_domain)
            .route_through(mailer);
        let mailer = match &fake_mail {
            Some(fake) => fake.route_through(mailer),
            None => mailer,
        };
        Ok(Self {
            pool,
            platform_domain: settings.platform_domain.as_str().into(),
            mailer,
            signup: Arc::new(settings.signup.clone()),
            limiter: Arc::new(RateLimiter::per_hour(
                "signup",
                settings.rate_limits.signup_per_hour,
                "Too many signup requests from this network. Try again later.",
            )),
            platform_tokens: Arc::new(PlatformTokenKeys::new(
                settings.platform_auth.jwt_secret.as_bytes(),
                Duration::from_secs(settings.platform_auth.access_token_ttl_secs),
            )),
            platform_refresh_token_ttl_secs: settings.platform_auth.refresh_token_ttl_secs,
            platform_login_limiter: Arc::new(RateLimiter::per_minute(
                "platform_login",
                settings.rate_limits.login_per_minute,
                "Too many sign-in attempts from this network. Try again shortly.",
            )),
            rate_limits: Arc::new(settings.rate_limits.clone()),
            registry,
            tokens: Arc::new(TokenKeys::new(
                settings.auth.jwt_secret.as_bytes(),
                Duration::from_secs(settings.auth.access_token_ttl_secs),
            )),
            internal_token: settings.domains.internal_token.as_str().into(),
            events: None,
            fake_mail,
            fake_mail_tokens: Arc::new(PlatformTokenKeys::new(
                settings.fake_mail.jwt_secret.as_bytes(),
                Duration::from_secs(settings.fake_mail.session_ttl_secs),
            )),
            fake_mail_limiter: Arc::new(RateLimiter::per_hour(
                "fake_mail_create",
                settings.fake_mail.create_per_hour,
                "Too many fake inboxes from this network. Try again later.",
            )),
        })
    }
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

pub fn app(state: AppState, http: &HttpSettings) -> Router {
    let routes = OpenApiRouter::new()
        .merge(signup::routes())
        .merge(fake_mail::routes())
        .merge(internal::routes())
        .merge(staff_auth::routes())
        .merge(staff::routes())
        .merge(organizations::routes())
        .merge(migrations::routes())
        .merge(audit::routes());
    mlms_http_common::build_app(ApiDoc::openapi(), routes, state, http)
        .route("/console", get(console_page))
}

/// A single-page admin console for platform staff: signs in against the
/// `/v1/platform/*` API on this same origin. No build step; embedded at
/// compile time like `media-sfu`'s dev browser page.
async fn console_page() -> Html<&'static str> {
    Html(include_str!("../static/console.html"))
}

/// Creates the first platform staff account from `platform_auth.bootstrap_*`
/// settings, if one isn't already there. Never overwrites an existing
/// account, so it's safe to leave the settings in place after first use.
pub async fn bootstrap_staff(pool: &PgPool, settings: &PlatformAuthSettings) -> anyhow::Result<()> {
    let (Some(email), Some(password)) = (&settings.bootstrap_email, &settings.bootstrap_password)
    else {
        return Ok(());
    };
    let email = email.trim().to_ascii_lowercase();
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM platform_staff WHERE lower(email) = $1)")
            .bind(&email)
            .fetch_one(pool)
            .await?;
    if exists {
        return Ok(());
    }
    let password_hash = staff::hash_password(password.clone())
        .await
        .map_err(anyhow::Error::from)?;
    sqlx::query(
        "INSERT INTO platform_staff (id, email, display_name, password_hash) \
         VALUES ($1, $2, 'Platform Admin', $3)",
    )
    .bind(mlms_core::new_id())
    .bind(&email)
    .bind(password_hash)
    .execute(pool)
    .await?;
    tracing::info!(%email, "bootstrapped the first platform staff account");
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use mlms_mail::Mailer;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn serves_the_console_page() {
        let settings = Settings::defaults(0);
        let mut db = settings.control_database.clone();
        db.url = "postgres://nobody:nothing@127.0.0.1:1/none".into();
        db.acquire_timeout_secs = 1;
        let pool = mlms_db::connect_lazy(&db).expect("lazy pool");
        let (mailer, _outbox) = Mailer::memory();
        let state = AppState::new(pool, &settings, mailer).expect("state");
        let router = app(state, &settings.http);

        let response = router
            .oneshot(
                Request::get("/console")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response.headers()[header::CONTENT_TYPE]
                .to_str()
                .expect("header")
                .starts_with("text/html")
        );
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let html = String::from_utf8(body.to_vec()).expect("utf8");
        assert!(html.contains("Platform Console"));
        assert!(html.contains("/v1/platform/auth/login"));
    }
}
