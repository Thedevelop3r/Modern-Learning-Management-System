//! Per-client-IP request limits (PLAN.md §8).
//!
//! [`build_app`](crate::build_app) records each request's [`ClientIp`]: the
//! connection's peer address, or the entry a trusted proxy appended to
//! `X-Forwarded-For` (`http.trusted_proxy_hops`). Handlers check it against a
//! [`RateLimiter`]. Limits are kept in memory, per process, unless a
//! [`RedisStore`] is attached — then the whole fleet shares one allowance.
//! Best-effort: an unreachable store, at startup or mid-flight, just falls
//! back to that process's own in-memory limit.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, FromRequestParts, Request};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use tokio::sync::OnceCell;

use crate::ApiError;

/// Forget idle clients once this many are tracked.
const RETAIN_RECENT_ABOVE: usize = 50_000;

/// Atomically counts a request in its window, setting the window's expiry on
/// the first one, and returns the new count alongside the window's
/// remaining seconds. One round trip either way.
const CHECK_SCRIPT: &str = r"
local current = redis.call('INCR', KEYS[1])
if current == 1 then
    redis.call('EXPIRE', KEYS[1], ARGV[1])
end
local ttl = redis.call('TTL', KEYS[1])
return {current, ttl}
";

/// The client address of a request, if known. Requests built without a
/// connection (such as in-process tests) have none and are not limited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientIp(pub Option<IpAddr>);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(parts
            .extensions
            .get::<ClientIp>()
            .copied()
            .unwrap_or(ClientIp(None)))
    }
}

/// Middleware storing the request's [`ClientIp`].
pub async fn record_client_ip(
    trusted_proxy_hops: usize,
    mut request: Request,
    next: Next,
) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    let ip = client_ip(request.headers(), peer, trusted_proxy_hops);
    request.extensions_mut().insert(ClientIp(ip));
    next.run(request).await
}

/// With no trusted proxies, the peer address. Otherwise the address the
/// outermost trusted proxy saw, which is `trusted_proxy_hops` entries from the
/// end of `X-Forwarded-For`; entries to its left are written by the client and
/// ignored. Falls back to the peer when the header is missing, too short or
/// malformed at that position.
pub fn client_ip(
    headers: &HeaderMap,
    peer: Option<IpAddr>,
    trusted_proxy_hops: usize,
) -> Option<IpAddr> {
    let forwarded = || {
        if trusted_proxy_hops == 0 {
            return None;
        }
        let entries: Vec<&str> = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(str::trim)
            .collect();
        let index = entries.len().checked_sub(trusted_proxy_hops)?;
        entries[index].parse::<IpAddr>().ok()
    };
    forwarded().or(peer).map(|ip| ip.to_canonical())
}

/// The key a client is limited under: its IPv4 address, or its IPv6 /64,
/// since one subscriber usually holds a whole /64.
fn limit_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            let prefix = u128::from(v6) & !((1_u128 << 64) - 1);
            IpAddr::V6(Ipv6Addr::from(prefix))
        }
    }
}

/// A connection to the shared rate-limit store. Cheap to clone (wraps
/// `redis::aio::ConnectionManager`, itself a multiplexed, auto-reconnecting
/// handle).
#[derive(Clone)]
pub struct RedisStore {
    manager: redis::aio::ConnectionManager,
}

impl RedisStore {
    pub async fn connect(url: &str) -> anyhow::Result<Self> {
        let client = redis::Client::open(url)?;
        let manager = client.get_connection_manager().await?;
        Ok(Self { manager })
    }

    /// Counts a request against `name`'s allowance for `key`, in a
    /// `window_secs`-wide fixed window shared by every process attached to
    /// this store. `Some(retry_after_secs)` once `limit` is reached in the
    /// current window, `None` while still within it.
    async fn check(
        &self,
        name: &str,
        key: IpAddr,
        limit: u32,
        window_secs: u64,
    ) -> anyhow::Result<Option<u64>> {
        let redis_key = format!("ratelimit:{name}:{key}");
        let mut conn = self.manager.clone();
        let (current, ttl): (u64, i64) = redis::Script::new(CHECK_SCRIPT)
            .key(redis_key)
            .arg(window_secs)
            .invoke_async(&mut conn)
            .await?;
        Ok((current > u64::from(limit)).then_some(ttl.max(1) as u64))
    }
}

/// This process's own per-key limit: GCRA (the generic cell rate
/// algorithm), allowing a burst of `limit` requests that then refills one
/// request every `window / limit`. Each key stores only its "theoretical
/// arrival time": the instant its allowance would be fully refilled.
struct LocalLimiter {
    /// Time one request takes to refill (`window / limit`).
    interval: Duration,
    /// How far ahead of now a key's arrival time may run (`window`).
    burst: Duration,
    keys: Mutex<HashMap<IpAddr, Instant>>,
}

impl LocalLimiter {
    fn new(limit: u32, window: Duration) -> Self {
        let limit = limit.max(1);
        Self {
            interval: window / limit,
            burst: window,
            keys: Mutex::new(HashMap::new()),
        }
    }

    /// `Err(wait)` when `key` has used its allowance.
    fn check(&self, key: IpAddr, now: Instant) -> Result<(), Duration> {
        let mut keys = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        if keys.len() > RETAIN_RECENT_ABOVE {
            keys.retain(|_, arrival| *arrival > now);
        }
        let arrival = keys.get(&key).copied().filter(|t| *t > now).unwrap_or(now);
        let next = arrival + self.interval;
        let ahead = next - now;
        if ahead > self.burst {
            return Err(ahead - self.burst);
        }
        keys.insert(key, next);
        Ok(())
    }
}

pub struct RateLimiter {
    /// This process's own limit, always enforced when no store is attached
    /// or it's unreachable.
    limiter: LocalLimiter,
    /// Set at most once, shortly after construction; see [`Self::attach_store`].
    store: OnceCell<RedisStore>,
    /// Redis key namespace, distinguishing this limiter from others sharing
    /// the same store (e.g. `login` vs `signup`).
    name: &'static str,
    limit: u32,
    window_secs: u64,
    detail: &'static str,
}

impl RateLimiter {
    /// Allows `per_minute` requests a minute per client, all at once if they like.
    pub fn per_minute(name: &'static str, per_minute: u32, detail: &'static str) -> Self {
        Self::new(name, per_minute, 60, detail)
    }

    /// Allows `per_hour` requests an hour per client, all at once if they like.
    pub fn per_hour(name: &'static str, per_hour: u32, detail: &'static str) -> Self {
        Self::new(name, per_hour, 3600, detail)
    }

    fn new(name: &'static str, limit: u32, window_secs: u64, detail: &'static str) -> Self {
        Self {
            limiter: LocalLimiter::new(limit, Duration::from_secs(window_secs)),
            store: OnceCell::new(),
            name,
            limit,
            window_secs,
            detail,
        }
    }

    /// Shares this limiter's allowance across every process attached to the
    /// same store, instead of each enforcing its own — so with N replicas a
    /// client can no longer reach N times the configured limit. A second
    /// call is ignored (the first store wins); there's only ever one caller,
    /// shortly after construction.
    pub fn attach_store(&self, store: RedisStore) {
        let _ = self.store.set(store);
    }

    /// Counts a request; refuses it with 429 and `Retry-After` when the
    /// client has used its allowance.
    pub async fn check(&self, client: ClientIp) -> Result<(), ApiError> {
        let Some(ip) = client.0 else {
            return Ok(());
        };
        let key = limit_key(ip);
        if let Some(store) = self.store.get() {
            match store
                .check(self.name, key, self.limit, self.window_secs)
                .await
            {
                Ok(None) => return Ok(()),
                Ok(Some(retry_after_secs)) => {
                    return Err(ApiError::TooManyRequests {
                        detail: self.detail.to_owned(),
                        retry_after_secs,
                    });
                }
                Err(err) => {
                    tracing::warn!(
                        name = self.name,
                        error = %err,
                        "rate limit store unreachable; falling back to this process's own limit"
                    );
                }
            }
        }

        self.limiter
            .check(key, Instant::now())
            .map_err(|wait| ApiError::TooManyRequests {
                detail: self.detail.to_owned(),
                retry_after_secs: wait.as_secs() + u64::from(wait.subsec_nanos() > 0),
            })
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn ip(value: &str) -> IpAddr {
        value.parse().expect("ip")
    }

    fn forwarded(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(
                "x-forwarded-for",
                HeaderValue::from_str(value).expect("header"),
            );
        }
        headers
    }

    #[test]
    fn uses_the_peer_without_trusted_proxies() {
        let headers = forwarded(&["198.51.100.1"]);
        assert_eq!(
            client_ip(&headers, Some(ip("10.0.0.2")), 0),
            Some(ip("10.0.0.2"))
        );
        assert_eq!(client_ip(&headers, None, 0), None);
        // IPv4 clients of a dual-stack listener arrive IPv4-mapped.
        assert_eq!(
            client_ip(&HeaderMap::new(), Some(ip("::ffff:192.0.2.7")), 0),
            Some(ip("192.0.2.7"))
        );
    }

    #[test]
    fn takes_the_entry_appended_by_the_outermost_trusted_proxy() {
        let peer = Some(ip("10.0.0.2"));
        let headers = forwarded(&["6.6.6.6, 198.51.100.1", "10.1.1.1"]);
        assert_eq!(client_ip(&headers, peer, 1), Some(ip("10.1.1.1")));
        assert_eq!(client_ip(&headers, peer, 2), Some(ip("198.51.100.1")));
        // Too few entries or a malformed one: the request didn't come through
        // the proxies as configured, so use the peer.
        assert_eq!(client_ip(&headers, peer, 4), peer);
        assert_eq!(client_ip(&forwarded(&["nonsense"]), peer, 1), peer);
        assert_eq!(client_ip(&HeaderMap::new(), peer, 1), peer);
    }

    #[test]
    fn limits_ipv6_clients_per_64() {
        assert_eq!(limit_key(ip("2001:db8:1:2:3:4:5:6")), ip("2001:db8:1:2::"));
        assert_eq!(limit_key(ip("192.0.2.7")), ip("192.0.2.7"));
    }

    #[test]
    fn local_limiter_refills_one_request_per_interval() {
        let limiter = LocalLimiter::new(3, Duration::from_secs(60));
        let key = ip("192.0.2.9");
        let start = Instant::now();
        for _ in 0..3 {
            assert!(limiter.check(key, start).is_ok());
        }
        assert_eq!(limiter.check(key, start), Err(Duration::from_secs(20)));
        // One request refills after 20 s, not the whole window.
        let later = start + Duration::from_secs(20);
        assert!(limiter.check(key, later).is_ok());
        assert!(limiter.check(key, later).is_err());
        // Fully refilled after a whole idle window.
        let idle = later + Duration::from_secs(60);
        for _ in 0..3 {
            assert!(limiter.check(key, idle).is_ok());
        }
    }

    #[tokio::test]
    async fn refuses_clients_over_their_allowance() {
        let limiter = RateLimiter::per_minute("test", 2, "slow down");
        let a = ClientIp(Some(ip("192.0.2.1")));
        let b = ClientIp(Some(ip("192.0.2.2")));
        assert!(limiter.check(a).await.is_ok());
        assert!(limiter.check(a).await.is_ok());
        let Err(ApiError::TooManyRequests {
            detail,
            retry_after_secs,
        }) = limiter.check(a).await
        else {
            panic!("expected 429");
        };
        assert_eq!(detail, "slow down");
        assert!((1..=30).contains(&retry_after_secs), "{retry_after_secs}");
        assert!(limiter.check(b).await.is_ok());
        for _ in 0..10 {
            assert!(limiter.check(ClientIp(None)).await.is_ok());
        }
    }
}
