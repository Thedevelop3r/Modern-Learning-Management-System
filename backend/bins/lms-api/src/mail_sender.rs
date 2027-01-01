//! Shared cached lookup for an organisation's verified sending-domain From
//! address (`no-reply@{domain}`), falling back to `None` (platform default)
//! when the organisation has no verified sending domain.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use sqlx::PgPool;
use uuid::Uuid;

const CACHE_TTL: Duration = Duration::from_secs(60);

struct SenderCache {
    ttl: Duration,
    entries: Mutex<HashMap<Uuid, (Option<String>, Instant)>>,
}

impl SenderCache {
    fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn get(&self, tenant_id: Uuid, now: Instant) -> Option<Option<String>> {
        let guard = self.entries.lock().ok()?;
        let (value, inserted_at) = guard.get(&tenant_id)?;
        if now.duration_since(*inserted_at) < self.ttl {
            Some(value.clone())
        } else {
            None
        }
    }

    fn insert(&self, tenant_id: Uuid, value: Option<String>, now: Instant) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.insert(tenant_id, (value, now));
        }
    }

    fn invalidate(&self, tenant_id: Uuid) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.remove(&tenant_id);
        }
    }
}

fn cache() -> &'static SenderCache {
    static CACHE: OnceLock<SenderCache> = OnceLock::new();
    CACHE.get_or_init(|| SenderCache::new(CACHE_TTL))
}

/// Drops any cached sender address for `tenant_id` (call after verifying or
/// deleting a sending domain).
pub(crate) fn invalidate(tenant_id: Uuid) {
    cache().invalidate(tenant_id);
}

/// Returns `Some("no-reply@{domain}")` if `tenant_id` currently has a
/// `verified` sending domain, or `None` to fall back to the platform default.
pub(crate) async fn sending_address(control: &PgPool, tenant_id: Uuid) -> Option<String> {
    let now = Instant::now();
    if let Some(cached) = cache().get(tenant_id, now) {
        return cached;
    }
    let domain: Option<String> = sqlx::query_scalar(
        "SELECT domain FROM mail_domains WHERE organization_id = $1 AND status = 'verified'",
    )
    .bind(tenant_id)
    .fetch_optional(control)
    .await
    .unwrap_or_else(|err| {
        tracing::warn!("looking up the sending domain failed: {err}");
        None
    });
    let address = domain.map(|domain| format!("no-reply@{domain}"));
    cache().insert(tenant_id, address.clone(), now);
    address
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sender_cache_returns_hit_and_expires() {
        let cache = SenderCache::new(Duration::from_secs(60));
        let tenant = Uuid::new_v4();
        let t0 = Instant::now();
        cache.insert(tenant, Some("no-reply@school.edu".to_owned()), t0);

        assert_eq!(
            cache.get(tenant, t0 + Duration::from_secs(30)),
            Some(Some("no-reply@school.edu".to_owned()))
        );
        assert_eq!(cache.get(tenant, t0 + Duration::from_secs(61)), None);

        cache.insert(tenant, None, t0);
        cache.invalidate(tenant);
        assert_eq!(cache.get(tenant, t0), None);
    }
}
