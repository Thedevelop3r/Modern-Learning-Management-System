use anyhow::Context;
use mlms_config::Settings;
use mlms_http_common::rate_limit::RedisStore;
use mlms_tenancy::TenantEvents;
use platform_api::AppState;

const SERVICE: &str = "platform-api";
const DEFAULT_PORT: u16 = 8081;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::load(DEFAULT_PORT).context("loading configuration")?;
    mlms_telemetry::init(SERVICE, settings.environment.json_logs());

    let pool = mlms_db::connect_lazy(&settings.control_database)
        .context("configuring control database pool")?;

    let mailer = mlms_mail::Mailer::from_settings(&settings.mail).context("configuring mail")?;

    platform_api::bootstrap_staff(&pool, &settings.platform_auth)
        .await
        .context("bootstrapping the first platform staff account")?;

    let mut state = AppState::new(pool, &settings, mailer).context("configuring platform state")?;
    state.events = match TenantEvents::connect(&settings.redis.url).await {
        Ok(events) => Some(events),
        Err(err) => {
            tracing::warn!(
                error = %err,
                "not publishing tenant status changes; other processes fall back to their cache TTL"
            );
            None
        }
    };
    match RedisStore::connect(&settings.redis.url).await {
        Ok(store) => {
            state.limiter.attach_store(store.clone());
            state.fake_mail_limiter.attach_store(store.clone());
            state.platform_login_limiter.attach_store(store);
        }
        Err(err) => {
            tracing::warn!(
                error = %err,
                "not sharing rate limits across processes; each enforces its own"
            );
        }
    }
    let app = platform_api::app(state, &settings.http);
    mlms_http_common::serve(app, settings.http.socket_addr()).await
}
