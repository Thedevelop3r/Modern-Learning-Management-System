//! Redis / Valkey pub/sub notifications for tenant and custom-domain status
//! changes (PLAN.md §4, §4.4).
//!
//! Every [`crate::TenantRegistry`] caches active tenants and custom domains
//! for up to 60 seconds, per process. Suspending or reactivating an
//! organisation, or a custom domain being removed or failing its periodic
//! ownership re-check, publishes here; every other process's registry hears
//! it and forgets the cached record, so the change takes effect immediately
//! instead of waiting out the TTL. This is an optimisation, not a
//! correctness requirement: a lost message, an unreachable Redis/Valkey, or a
//! process that never subscribed all just mean that process falls back to
//! the existing TTL — nothing breaks.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use redis::aio::ConnectionManager;

use crate::TenantRegistry;

const CHANNEL_STATUS: &str = "tenancy.status_changed";
const CHANNEL_DOMAIN: &str = "tenancy.domain_changed";
/// Matches both channels above in one pattern subscription.
const CHANNEL_ALL: &str = "tenancy.*";

const RECONNECT_BACKOFF: Duration = Duration::from_secs(1);

/// A connection to Redis/Valkey pub/sub for publishing or subscribing to
/// tenant and custom-domain status changes. Cheap to clone (wraps
/// `redis::Client` and a shared `ConnectionManager`).
#[derive(Clone)]
pub struct TenantEvents {
    client: redis::Client,
    publisher: ConnectionManager,
}

impl TenantEvents {
    pub async fn connect(url: &str) -> anyhow::Result<Self> {
        let client = redis::Client::open(url)?;
        let publisher = client.get_connection_manager().await?;
        Ok(Self { client, publisher })
    }

    /// Tells every subscriber to forget its cached record for this slug.
    /// Best-effort: logs and otherwise ignores a publish failure, since the
    /// existing cache TTL is the fallback this exists to shorten, not
    /// replace.
    pub async fn publish_status_changed(&self, slug: &str) {
        self.publish(CHANNEL_STATUS, slug).await;
    }

    /// Tells every subscriber to forget its cached record for this custom
    /// domain hostname. Same best-effort guarantee as
    /// [`Self::publish_status_changed`].
    pub async fn publish_domain_changed(&self, hostname: &str) {
        self.publish(CHANNEL_DOMAIN, hostname).await;
    }

    async fn publish(&self, channel: &'static str, payload: &str) {
        let mut conn = self.publisher.clone();
        let result: Result<i64, redis::RedisError> = redis::cmd("PUBLISH")
            .arg(channel)
            .arg(payload)
            .query_async(&mut conn)
            .await;
        if let Err(err) = result {
            tracing::warn!(
                channel,
                payload,
                error = %err,
                "failed to publish a tenancy event"
            );
        }
    }

    /// Subscribes to `tenancy.*` and forgets `registry`'s cached record for
    /// every slug or hostname heard. If the pub/sub connection drops, this
    /// reconnects in a loop and clears the entire tenant cache once on
    /// reconnect so nothing stale survives the disconnect gap.
    pub async fn subscribe_status_changes(
        self,
        registry: Arc<TenantRegistry>,
    ) -> anyhow::Result<()> {
        let mut pubsub = self.client.get_async_pubsub().await?;
        pubsub.psubscribe(CHANNEL_ALL).await?;

        loop {
            {
                let mut messages = pubsub.on_message();
                while let Some(message) = messages.next().await {
                    let Ok(payload) = message.get_payload::<String>() else {
                        continue;
                    };
                    match message.get_channel_name() {
                        CHANNEL_STATUS => registry.forget_slug(&payload).await,
                        CHANNEL_DOMAIN => registry.forget_custom_domain(&payload).await,
                        _ => {}
                    }
                }
            }

            tracing::warn!("Redis tenancy pub/sub stream ended; attempting to reconnect");
            loop {
                tokio::time::sleep(RECONNECT_BACKOFF).await;
                match self.client.get_async_pubsub().await {
                    Ok(mut fresh) => match fresh.psubscribe(CHANNEL_ALL).await {
                        Ok(()) => {
                            pubsub = fresh;
                            registry.clear_cached_records().await;
                            tracing::info!(
                                "reconnected to Redis tenancy pub/sub; cleared tenant cache"
                            );
                            break;
                        }
                        Err(err) => {
                            tracing::warn!(
                                error = %err,
                                "failed to resubscribe to Redis tenancy pub/sub; retrying"
                            );
                        }
                    },
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "failed to reconnect to Redis tenancy pub/sub; retrying"
                        );
                    }
                }
            }
        }
    }
}
