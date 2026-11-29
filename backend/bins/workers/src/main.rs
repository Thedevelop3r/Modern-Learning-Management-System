use anyhow::Context;
use mlms_config::Settings;
use workers::Worker;

const SERVICE: &str = "workers";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // No HTTP server; the port setting is unused.
    let settings = Settings::load(0).context("loading configuration")?;
    mlms_telemetry::init(SERVICE, settings.environment.json_logs());

    let worker = Worker::from_settings(&settings).context("configuring worker")?;
    tracing::info!("workers started");
    worker
        .run_until(mlms_http_common::server::shutdown_signal())
        .await;
    Ok(())
}
