//! Tracing and logging setup shared by all services.
//!
//! The log level is controlled with the standard `RUST_LOG` / `LOG_LEVEL`-style
//! filter via the `MLMS_LOG` environment variable (e.g. `MLMS_LOG=debug,sqlx=warn`).
//! OpenTelemetry export will be layered in here later (PLAN.md §4).

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

pub fn init(service: &'static str, json: bool) {
    let filter = std::env::var("MLMS_LOG")
        .ok()
        .and_then(|spec| EnvFilter::try_new(spec).ok())
        .unwrap_or_else(|| EnvFilter::new("info"));

    let registry = tracing_subscriber::registry().with(filter);
    if json {
        registry
            .with(fmt::layer().json().with_current_span(true))
            .init();
    } else {
        registry.with(fmt::layer()).init();
    }

    tracing::info!(service, "telemetry initialised");
}
