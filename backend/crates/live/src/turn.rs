//! Time-limited TURN credentials using coturn's REST API scheme
//! (`--use-auth-secret`): the username is `{expiry}:{user}` and the password
//! is `base64(HMAC-SHA1(secret, username))`. coturn verifies them with the
//! shared secret, so no per-user state is stored.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;

/// Returns `(username, credential)` valid until `now + ttl`.
pub fn turn_credentials(
    secret: &[u8],
    user: &str,
    ttl: Duration,
    now: SystemTime,
) -> (String, String) {
    let now_secs = now
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let username = format!("{}:{user}", now_secs + ttl.as_secs());
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC accepts keys of any length"));
    mac.update(username.as_bytes());
    let credential = STANDARD.encode(mac.finalize().into_bytes());
    (username, credential)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_coturn_rest_api_scheme() {
        // Reference value computed with Python's hmac/hashlib.
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let (username, credential) = turn_credentials(
            b"mlms-dev-turn-secret",
            "alice",
            Duration::from_secs(3_600),
            now,
        );
        assert_eq!(username, "1700003600:alice");
        assert_eq!(credential, "pALvFuIcIpg3sbUn0z0/3vwQ6/U=");
    }
}
