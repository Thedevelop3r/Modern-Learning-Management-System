//! NATS notifications for tenant and custom-domain status changes (PLAN.md
//! §4, §4.4).
//!
//! Every [`crate::TenantRegistry`] caches active tenants and custom domains
//! for up to 60 seconds, per process. Suspending or reactivating an
//! organisation, or a custom domain being removed or failing its periodic
//! ownership re-check, publishes here; every other process's registry hears
//! it and forgets the cached record, so the change takes effect immediately
//! instead of waiting out the TTL. This is an optimisation, not a
//! correctness requirement: a lost message, an unreachable NATS, or a
//! process that never subscribed all just mean that process falls back to
//! the existing TTL — nothing breaks.

use std::sync::Arc;

use futures_util::StreamExt;

use crate::TenantRegistry;

const SUBJECT_STATUS: &str = "tenancy.status_changed";
const SUBJECT_DOMAIN: &str = "tenancy.domain_changed";
/// Matches both subjects above in one subscription (NATS single-token wildcard).
const SUBJECT_ALL: &str = "tenancy.*";

/// A connection to the event bus, for publishing or subscribing to tenant
/// and custom-domain status changes. Cheap to clone (wraps
/// `async_nats::Client`, itself a cheap handle to a shared connection).
#[derive(Clone)]
pub struct TenantEvents {
    client: async_nats::Client,
}

impl TenantEvents {
    pub async fn connect(url: &str) -> anyhow::Result<Self> {
        let client = async_nats::connect(url).await?;
        Ok(Self { client })
    }

    /// Tells every subscriber to forget its cached record for this slug.
    /// Best-effort: logs and otherwise ignores a publish failure, since the
    /// existing cache TTL is the fallback this exists to shorten, not
    /// replace.
    pub async fn publish_status_changed(&self, slug: &str) {
        self.publish(SUBJECT_STATUS, slug).await;
    }

    /// Tells every subscriber to forget its cached record for this custom
    /// domain hostname. Same best-effort guarantee as
    /// [`Self::publish_status_changed`].
    pub async fn publish_domain_changed(&self, hostname: &str) {
        self.publish(SUBJECT_DOMAIN, hostname).await;
    }

    async fn publish(&self, subject: &'static str, payload: &str) {
        if let Err(err) = self
            .client
            .publish(subject, payload.as_bytes().to_vec().into())
            .await
        {
            tracing::warn!(subject, payload, error = %err, "failed to publish a tenancy event");
        }
    }

    /// Runs until the connection ends, forgetting `registry`'s cached record
    /// for every slug or hostname heard. Takes `self` by value so the
    /// returned future is `'static` and can be spawned as a background task
    /// at startup; a subscribe failure is left to the caller to log and
    /// ignore, since every consumer already tolerates missing this entirely.
    pub async fn subscribe_status_changes(
        self,
        registry: Arc<TenantRegistry>,
    ) -> anyhow::Result<()> {
        let mut messages = self.client.subscribe(SUBJECT_ALL).await?;
        while let Some(message) = messages.next().await {
            let Ok(payload) = std::str::from_utf8(&message.payload) else {
                continue;
            };
            match message.subject.as_str() {
                SUBJECT_STATUS => registry.forget_slug(payload).await,
                SUBJECT_DOMAIN => registry.forget_custom_domain(payload).await,
                _ => {}
            }
        }
        Ok(())
    }
}
