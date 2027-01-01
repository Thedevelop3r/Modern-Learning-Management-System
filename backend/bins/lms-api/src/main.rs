use std::sync::Arc;

use anyhow::Context;
use lms_api::AppState;
use mlms_config::Settings;
use mlms_http_common::rate_limit::RedisStore;
use mlms_tenancy::{TenantEvents, TenantRegistry};

const SERVICE: &str = "lms-api";
const DEFAULT_PORT: u16 = 8080;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::load(DEFAULT_PORT).context("loading configuration")?;
    mlms_telemetry::init(SERVICE, settings.environment.json_logs());

    let mut state = AppState::from_settings(&settings)?;
    spawn_tenant_event_subscriber(settings.redis.url.clone(), state.registry.clone());
    state.events = match TenantEvents::connect(&settings.redis.url).await {
        Ok(events) => Some(events),
        Err(err) => {
            tracing::warn!(
                error = %err,
                "not publishing custom-domain changes; other processes fall back to their cache TTL"
            );
            None
        }
    };
    match RedisStore::connect(&settings.redis.url).await {
        Ok(store) => {
            state.limits.login.attach_store(store.clone());
            state.limits.refresh.attach_store(store.clone());
            state.limits.applications.attach_store(store);
        }
        Err(err) => {
            tracing::warn!(
                error = %err,
                "not sharing rate limits across processes; each enforces its own"
            );
        }
    }
    let app = lms_api::app(state, &settings.http);
    mlms_http_common::serve(app, settings.http.socket_addr()).await
}

/// Keeps this process's tenant cache in step with organisation status
/// changes made elsewhere, instead of waiting out its TTL. Best-effort: an
/// unreachable NATS is logged and otherwise ignored, since every consumer
/// already tolerates missing this entirely (the TTL is the fallback).
fn spawn_tenant_event_subscriber(url: String, registry: Arc<TenantRegistry>) {
    tokio::spawn(async move {
        let events = match TenantEvents::connect(&url).await {
            Ok(events) => events,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "not subscribed to tenant status changes; the cache TTL still applies"
                );
                return;
            }
        };
        if let Err(err) = events.subscribe_status_changes(registry).await {
            tracing::warn!(error = %err, "tenant status change subscription ended");
        }
    });
}
