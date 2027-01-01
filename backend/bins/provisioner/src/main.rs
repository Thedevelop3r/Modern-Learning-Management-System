use anyhow::Context;
use mlms_config::Settings;
use mlms_tenancy::TenantEvents;
use provisioner::Provisioner;

const SERVICE: &str = "provisioner";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // The provisioner serves no HTTP yet; the port setting is unused.
    let settings = Settings::load(0).context("loading configuration")?;
    mlms_telemetry::init(SERVICE, settings.environment.json_logs());

    let mut provisioner = Provisioner::from_settings(&settings)?;
    match TenantEvents::connect(&settings.redis.url).await {
        Ok(events) => provisioner = provisioner.with_events(events),
        Err(err) => tracing::warn!(
            error = %err,
            "not publishing custom-domain changes; other processes fall back to their cache TTL"
        ),
    }
    tracing::info!("provisioner started");
    provisioner
        .run_until(mlms_http_common::server::shutdown_signal())
        .await;
    Ok(())
}
