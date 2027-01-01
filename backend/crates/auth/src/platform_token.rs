//! Short-lived HS256 access tokens for platform staff (PLAN.md §6).
//!
//! Platform staff are not scoped to a tenant, so these carry no `tid` claim,
//! and are signed with their own secret: a tenant or SFU token must never
//! verify as a platform one, and vice versa.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mlms_jwt::{SigningKey, Validation, decode_hs256, encode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::token::TokenError;

const LEEWAY_SECS: u64 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformClaims {
    /// Staff id within the control database.
    pub sub: Uuid,
    /// Session id within the control database.
    pub sid: Uuid,
    pub iat: u64,
    pub exp: u64,
}

/// Signing and verification keys. Not `Debug`, to keep the secret out of logs.
#[derive(Clone)]
pub struct PlatformTokenKeys {
    secret: Vec<u8>,
    ttl: Duration,
}

impl PlatformTokenKeys {
    pub fn new(secret: &[u8], ttl: Duration) -> Self {
        Self {
            secret: secret.to_vec(),
            ttl,
        }
    }

    pub fn issue(
        &self,
        staff_id: Uuid,
        session_id: Uuid,
    ) -> Result<(String, PlatformClaims), TokenError> {
        self.issue_at(staff_id, session_id, now_secs())
    }

    fn issue_at(
        &self,
        staff_id: Uuid,
        session_id: Uuid,
        now: u64,
    ) -> Result<(String, PlatformClaims), TokenError> {
        let claims = PlatformClaims {
            sub: staff_id,
            sid: session_id,
            iat: now,
            exp: now + self.ttl.as_secs(),
        };
        let token = encode(None, &claims, SigningKey::Hs256(&self.secret))
            .map_err(|err| TokenError::Issue(err.to_string()))?;
        Ok((token, claims))
    }

    pub fn verify(&self, token: &str) -> Result<PlatformClaims, TokenError> {
        let validation = Validation {
            audience: None,
            leeway_secs: LEEWAY_SECS,
            require_exp: true,
            require_sub: true,
        };
        decode_hs256::<PlatformClaims>(token, &self.secret, &validation)
            .map_err(|_| TokenError::Invalid)
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"a-test-secret-that-is-at-least-32-bytes-long";

    fn keys() -> PlatformTokenKeys {
        PlatformTokenKeys::new(SECRET, Duration::from_secs(900))
    }

    #[test]
    fn issues_and_verifies_tokens_with_no_tenant_claim() {
        let staff = Uuid::now_v7();
        let session = Uuid::now_v7();
        let (token, claims) = keys().issue(staff, session).expect("issue");

        let verified = keys().verify(&token).expect("verify");
        assert_eq!(verified, claims);
        assert_eq!(verified.sub, staff);
        assert_eq!(verified.sid, session);
        assert_eq!(verified.exp - verified.iat, 900);
    }

    #[test]
    fn rejects_tokens_signed_with_another_secret() {
        let (token, _) = PlatformTokenKeys::new(
            b"another-secret-that-is-also-32-bytes-long!",
            Duration::from_secs(900),
        )
        .issue(Uuid::now_v7(), Uuid::now_v7())
        .expect("issue");
        assert!(matches!(keys().verify(&token), Err(TokenError::Invalid)));
    }

    #[test]
    fn rejects_expired_tokens() {
        let long_ago = now_secs() - 3_600;
        let (token, _) = keys()
            .issue_at(Uuid::now_v7(), Uuid::now_v7(), long_ago)
            .expect("issue");
        assert!(matches!(keys().verify(&token), Err(TokenError::Invalid)));
    }

    #[test]
    fn rejects_tampered_tokens() {
        let (token, _) = keys().issue(Uuid::now_v7(), Uuid::now_v7()).expect("issue");
        let tampered = format!("{token}x");
        assert!(matches!(keys().verify(&tampered), Err(TokenError::Invalid)));
    }
}
