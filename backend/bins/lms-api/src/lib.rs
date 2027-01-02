//! `lms-api`: tenant-facing LMS API (PLAN.md §4).
//!
//! Every `/v1` request is routed to an organisation by its `Host` header
//! (platform subdomain or verified custom domain) before handlers run. The
//! library exposes the router so integration tests can drive it directly.

pub mod accounts;
pub mod admission_mail;
pub mod admissions;
pub mod analytics;
pub mod announcements;
pub mod applicants;
pub mod assignments;
pub mod at_risk;
pub mod attendance;
pub mod audit;
pub mod auth;
pub mod authz;
pub mod avatars;
pub mod calculation;
pub mod calendar;
pub mod calendar_feed;
pub mod certificates;
pub mod chat;
pub mod checkin;
pub mod content;
pub mod courses;
pub mod coursework;
pub mod credentials;
pub mod csv_import;
pub mod custom_fields;
pub mod dashboard;
pub mod discussions;
pub mod domains;
pub mod enrollments;
pub mod exams;
pub mod finance;
pub mod grade_change_requests;
pub mod grading;
pub mod leave_requests;
pub mod library;
pub mod live;
pub mod live_breakouts;
pub mod live_ide;
pub mod live_polls;
pub mod live_sessions;
pub mod live_whiteboard;
pub mod mail;
pub mod mail_domains;
pub mod interoperability;
pub mod mail_sender;
pub mod meetings;
pub mod notes;
pub mod messaging_channels;
pub mod notifications;
pub mod organization;
pub mod pdf_labels;
pub mod payments;
pub mod pdf_text;
pub mod portal;
pub mod programs;
pub mod promotion;
pub mod public;
pub mod push;
pub mod quizzes;
pub mod report_cards;
pub mod results_workflow;
pub mod roles;
pub mod rubrics;
pub mod sessions;
pub mod setup;
pub mod staff;
pub mod staff_attendance;
pub mod staff_import;
pub mod storage;
pub mod structure;
pub mod student_import;
pub mod students;
pub mod system;
pub mod templates;
pub mod tenant;
pub mod throttle;
pub mod timetable;
pub mod two_factor;
pub mod usage;
pub mod webhooks;
pub mod oidc;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::extract::FromRef;
use axum::middleware;
use mlms_auth::TokenKeys;
use mlms_config::{
    DeploymentMode, DomainSettings, HttpSettings, LiveSettings, ObjectStorageSettings, Settings,
    TenantDatabaseSettings,
};
use mlms_live::RoomTokenKeys;
use mlms_secrets::SecretBox;
use mlms_storage::S3Client;
use mlms_tenancy::{TenantEvents, TenantRegistry};
use sqlx::PgPool;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Modern LMS API",
        description = "Tenant-facing LMS API. The organisation is selected by the request's Host header."
    ),
    modifiers(&BearerAuth)
)]
pub struct ApiDoc;

struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .bearer_format("JWT")
                    .build(),
            ),
        );
    }
}

#[derive(Clone)]
pub struct AppState {
    /// Control database.
    pub control: PgPool,
    pub registry: Arc<TenantRegistry>,
    pub tokens: Arc<TokenKeys>,
    /// Lifetime of an unused refresh token.
    pub refresh_token_ttl_secs: u64,
    pub room_tokens: Arc<RoomTokenKeys>,
    pub live: Arc<LiveSettings>,
    pub limits: Arc<throttle::Limits>,
    /// Apex domain for tenant subdomains, e.g. `modernlms.app`.
    pub platform_domain: Arc<str>,
    /// `http.trust_forwarded_host`: resolve the tenant from
    /// `X-Forwarded-Host` when present (see `tenant::resolve_tenant`).
    pub trust_forwarded_host: bool,
    /// The web app, for links in emails (`web.base_url`).
    pub web: Arc<mlms_config::WebSettings>,
    /// Signs admission-portal applicant sessions (`applicants::token_keys`).
    pub applicant_tokens: Arc<mlms_auth::PlatformTokenKeys>,
    pub domains: Arc<DomainSettings>,
    /// Checks custom domain ownership records.
    pub verifier: mlms_domains::Verifier,
    /// Seals secrets stored in tenant databases, such as TOTP keys.
    pub secrets: Arc<SecretBox>,
    pub require_admin_two_factor: bool,
    /// Sends sign-in details.
    pub mailer: mlms_mail::Mailer,
    /// Development fake inboxes (`None` unless `Settings::fake_mail_active`):
    /// `mailer` delivers mail for fake addresses into them, and applicants
    /// can ask for one at signup.
    pub fake_mail: Option<mlms_fakemail::FakeMail>,
    /// Delivers mail for every organisation's LMS addresses
    /// (`{slug}.mail.{platform_domain}`) into their mailboxes; `mailer`
    /// routes through it.
    pub lms_mail: mlms_lmsmail::LmsMail,
    /// Creates a real Amazon SES v2 domain identity (Easy DKIM) for a
    /// sending domain. `None` when `settings.mail.ses` isn't configured --
    /// `mail_domains.rs` falls back to its own scaffold DKIM token, same as
    /// before this integration existed.
    pub ses: Option<mlms_mail::SesClient>,
    /// Sends push notifications — a real FCM/APNs transport when
    /// `settings.push` has credentials configured, logged only otherwise
    /// (see `mlms_push`'s own doc comment).
    pub pusher: mlms_push::Pusher,
    /// Tenant buckets for course content uploads/downloads (PLAN.md §5).
    pub storage: S3Client,
    pub object_storage: Arc<ObjectStorageSettings>,
    /// Publishes custom-domain status changes so other processes' tenant
    /// caches don't have to wait out their TTL. `None` when NATS isn't
    /// reachable at startup; the change still applies, just without that
    /// shortcut.
    pub events: Option<TenantEvents>,
    /// Multi-tenant (default) vs standalone single-organisation deployment mode.
    pub deployment_mode: DeploymentMode,
    pub region: String,
    pub tenant_databases: Arc<TenantDatabaseSettings>,
    /// One-time token protecting `POST /v1/public/setup` in standalone mode.
    pub setup_token: Option<String>,
}

/// `mailer`, delivering into development fake inboxes (when active) and
/// organisations' LMS mailboxes instead of over its own transport.
pub fn route_local_mail(
    mailer: mlms_mail::Mailer,
    fake_mail: Option<&mlms_fakemail::FakeMail>,
    lms_mail: &mlms_lmsmail::LmsMail,
) -> mlms_mail::Mailer {
    let mailer = lms_mail.route_through(mailer);
    match fake_mail {
        Some(fake) => fake.route_through(mailer),
        None => mailer,
    }
}

impl AppState {
    /// The organisation's LMS mail domain, `{slug}.mail.{platform_domain}`.
    pub fn mail_domain(&self, slug: &str) -> String {
        mlms_lmsmail::mail_domain(slug, &self.platform_domain)
    }

    pub fn from_settings(settings: &Settings) -> anyhow::Result<Self> {
        let control = mlms_db::connect_lazy(&settings.control_database)
            .context("configuring control database pool")?;
        let secrets =
            SecretBox::from_hex(&settings.secrets.encryption_key).context("loading secrets key")?;
        let registry = Arc::new(
            TenantRegistry::new(
                control.clone(),
                settings.platform_domain.clone(),
                secrets,
                &settings.tenant_databases,
            )
            .with_standalone(settings.deployment.mode.is_standalone()),
        );
        let lms_mail = mlms_lmsmail::LmsMail::new(registry.clone(), &settings.platform_domain);
        let tokens = TokenKeys::new(
            settings.auth.jwt_secret.as_bytes(),
            Duration::from_secs(settings.auth.access_token_ttl_secs),
        );
        let fake_mail = settings
            .fake_mail_active()
            .then(|| mlms_fakemail::FakeMail::new(control.clone(), &settings.fake_mail.domain));
        let room_tokens = RoomTokenKeys::new(
            settings.live.room_token_secret.as_bytes(),
            Duration::from_secs(settings.live.room_token_ttl_secs),
        );
        let setup_token = if settings.deployment.mode.is_standalone() {
            match settings
                .standalone
                .setup_token
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(tok) => Some(tok.to_owned()),
                None => {
                    let generated = mlms_secrets::generate_password(24);
                    tracing::info!(
                        setup_token = %generated,
                        "standalone mode: one-time setup token generated (used only if no organisation exists yet)"
                    );
                    Some(generated)
                }
            }
        } else {
            None
        };
        Ok(Self {
            control,
            registry,
            tokens: Arc::new(tokens),
            refresh_token_ttl_secs: settings.auth.refresh_token_ttl_secs,
            room_tokens: Arc::new(room_tokens),
            live: Arc::new(settings.live.clone()),
            limits: Arc::new(throttle::Limits::from_settings(&settings.rate_limits)),
            platform_domain: settings.platform_domain.as_str().into(),
            trust_forwarded_host: settings.http.trust_forwarded_host,
            web: Arc::new(settings.web.clone()),
            applicant_tokens: Arc::new(applicants::token_keys(&settings.auth.jwt_secret)),
            domains: Arc::new(settings.domains.clone()),
            verifier: mlms_domains::Verifier::system().context("configuring the DNS resolver")?,
            secrets: Arc::new(
                SecretBox::from_hex(&settings.secrets.encryption_key)
                    .context("loading secrets key")?,
            ),
            require_admin_two_factor: settings.auth.require_admin_two_factor,
            mailer: route_local_mail(
                mlms_mail::Mailer::from_settings(&settings.mail).context("configuring mail")?,
                fake_mail.as_ref(),
                &lms_mail,
            ),
            fake_mail,
            lms_mail,
            ses: mlms_mail::SesClient::from_settings(&settings.mail.ses),
            pusher: mlms_push::Pusher::from_settings(&settings.push).context("configuring push")?,
            storage: mlms_storage::client(&settings.object_storage),
            object_storage: Arc::new(settings.object_storage.clone()),
            events: None,
            deployment_mode: settings.deployment.mode,
            region: settings.region.clone(),
            tenant_databases: Arc::new(settings.tenant_databases.clone()),
            setup_token,
        })
    }
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.control.clone()
    }
}

pub fn app(state: AppState, http: &HttpSettings) -> Router {
    let tenant_routes = OpenApiRouter::new()
        .merge(public::routes())
        .merge(admissions::routes())
        .merge(admission_mail::routes())
        .merge(applicants::routes())
        .merge(portal::routes())
        .merge(auth::routes())
        .merge(sessions::routes())
        .merge(live::routes())
        .merge(live_sessions::routes())
        .merge(live_polls::routes())
        .merge(live_whiteboard::routes())
        .merge(live_breakouts::routes())
        .merge(live_ide::routes())
        .merge(structure::routes())
        .merge(roles::routes())
        .merge(audit::routes())
        .merge(organization::routes())
        .merge(templates::routes())
        .merge(staff::routes())
        .merge(assignments::routes())
        .merge(staff_import::routes())
        .merge(programs::routes())
        .merge(calendar::routes())
        .merge(calendar_feed::routes())
        .merge(checkin::routes())
        .merge(courses::routes())
        .merge(students::routes())
        .merge(enrollments::routes())
        .merge(grading::routes())
        .merge(timetable::routes())
        .merge(content::routes())
        .merge(attendance::routes())
        .merge(exams::routes())
        .merge(at_risk::routes())
        .merge(analytics::routes())
        .merge(coursework::routes())
        .merge(rubrics::routes())
        .merge(quizzes::routes())
        .merge(student_import::routes())
        .merge(domains::routes())
        .merge(mail::routes())
        .merge(mail_domains::routes())
        .merge(meetings::routes())
        .merge(two_factor::routes())
        .merge(announcements::routes())
        .merge(notifications::routes())
        .merge(dashboard::routes())
        .merge(push::routes())
        .merge(calculation::routes())
        .merge(results_workflow::routes())
        .merge(grade_change_requests::routes())
        .merge(report_cards::routes())
        .merge(promotion::routes())
        .merge(finance::routes())
        .merge(payments::routes())
        .merge(notes::routes())
        .merge(leave_requests::routes())
        .merge(staff_attendance::routes())
        .merge(chat::routes())
        .merge(library::routes())
        .merge(custom_fields::routes())
        .merge(certificates::routes())
        .merge(avatars::routes())
        .merge(webhooks::routes())
        .merge(oidc::routes())
        .merge(system::routes())
        .merge(messaging_channels::routes())
        .merge(interoperability::routes())
        .merge(discussions::routes())
        .merge(usage::routes())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            tenant::resolve_tenant,
        ));
    let routes = OpenApiRouter::new()
        .merge(setup::routes())
        .merge(tenant_routes);
    mlms_http_common::build_app(ApiDoc::openapi(), routes, state, http)
}
