//! Short-lived HS256 access tokens bound to a tenant and a session
//! (PLAN.md §5).
//!
//! The `tid` claim must match the tenant resolved from the request host, and
//! the `sid` session must still be live; callers enforce both.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use mlms_core::TenantId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const LEEWAY_SECS: u64 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessClaims {
    /// User id within the tenant database.
    pub sub: Uuid,
    /// Tenant (organisation) id.
    pub tid: Uuid,
    /// Session id within the tenant database.
    pub sid: Uuid,
    pub iat: u64,
    pub exp: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    #[error("failed to issue token: {0}")]
    Issue(String),
    #[error("invalid or expired token")]
    Invalid,
}

/// Signing and verification keys. Not `Debug`, to keep the secret out of logs.
#[derive(Clone)]
pub struct TokenKeys {
    encoding: EncodingKey,
    decoding: DecodingKey,
    ttl: Duration,
}

impl TokenKeys {
    pub fn new(secret: &[u8], ttl: Duration) -> Self {
        Self {
            encoding: EncodingKey::from_secret(secret),
            decoding: DecodingKey::from_secret(secret),
            ttl,
        }
    }

    pub fn issue(
        &self,
        user_id: Uuid,
        tenant_id: TenantId,
        session_id: Uuid,
    ) -> Result<(String, AccessClaims), TokenError> {
        self.issue_at(user_id, tenant_id, session_id, now_secs())
    }

    fn issue_at(
        &self,
        user_id: Uuid,
        tenant_id: TenantId,
        session_id: Uuid,
        now: u64,
    ) -> Result<(String, AccessClaims), TokenError> {
        let claims = AccessClaims {
            sub: user_id,
            tid: tenant_id.as_uuid(),
            sid: session_id,
            iat: now,
            exp: now + self.ttl.as_secs(),
        };
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
            .map_err(|err| TokenError::Issue(err.to_string()))?;
        Ok((token, claims))
    }

    pub fn verify(&self, token: &str) -> Result<AccessClaims, TokenError> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = LEEWAY_SECS;
        validation.set_required_spec_claims(&["exp", "sub"]);
        decode::<AccessClaims>(token, &self.decoding, &validation)
            .map(|data| data.claims)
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

    fn keys() -> TokenKeys {
        TokenKeys::new(SECRET, Duration::from_secs(900))
    }

    #[test]
    fn issues_and_verifies_tenant_and_session_bound_tokens() {
        let user = Uuid::now_v7();
        let session = Uuid::now_v7();
        let tenant = TenantId::new();
        let (token, claims) = keys().issue(user, tenant, session).expect("issue");

        let verified = keys().verify(&token).expect("verify");
        assert_eq!(verified, claims);
        assert_eq!(verified.sub, user);
        assert_eq!(verified.tid, tenant.as_uuid());
        assert_eq!(verified.sid, session);
        assert_eq!(verified.exp - verified.iat, 900);
    }

    #[test]
    fn rejects_tokens_signed_with_another_secret() {
        let (token, _) = TokenKeys::new(
            b"another-secret-that-is-also-32-bytes-long!",
            Duration::from_secs(900),
        )
        .issue(Uuid::now_v7(), TenantId::new(), Uuid::now_v7())
        .expect("issue");
        assert!(matches!(keys().verify(&token), Err(TokenError::Invalid)));
    }

    #[test]
    fn rejects_expired_tokens() {
        let long_ago = now_secs() - 3_600;
        let (token, _) = keys()
            .issue_at(Uuid::now_v7(), TenantId::new(), Uuid::now_v7(), long_ago)
            .expect("issue");
        assert!(matches!(keys().verify(&token), Err(TokenError::Invalid)));
    }

    #[test]
    fn rejects_tampered_tokens() {
        let (token, _) = keys()
            .issue(Uuid::now_v7(), TenantId::new(), Uuid::now_v7())
            .expect("issue");
        let tampered = format!("{token}x");
        assert!(matches!(keys().verify(&tampered), Err(TokenError::Invalid)));
    }
}
