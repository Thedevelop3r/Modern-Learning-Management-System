//! Room tokens (PLAN.md §7).
//!
//! `lms-api` issues a token after checking the user may join; `media-sfu`
//! verifies it on `join`. Tokens use their own secret and audience, so an SFU
//! node never holds the key that signs API access tokens, and neither kind of
//! token is accepted in place of the other.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use mlms_core::TenantId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::protocol::LiveRole;

pub const AUDIENCE: &str = "mlms-live";
const LEEWAY_SECS: u64 = 10;
const MAX_ROOM_NAME_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomClaims {
    /// User id within the tenant database.
    pub sub: Uuid,
    /// Tenant (organisation) id.
    pub tid: Uuid,
    pub room: String,
    pub name: String,
    pub role: LiveRole,
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
}

impl RoomClaims {
    /// SFU-wide room identity. Equal room names in different organisations never meet.
    pub fn room_key(&self) -> String {
        format!("{}/{}", self.tid, self.room)
    }
}

/// What a token admits its holder to.
#[derive(Debug, Clone)]
pub struct RoomGrant {
    pub user_id: Uuid,
    pub tenant_id: TenantId,
    pub room: String,
    pub display_name: String,
    pub role: LiveRole,
}

#[derive(Debug, thiserror::Error)]
pub enum RoomTokenError {
    #[error("failed to issue room token: {0}")]
    Issue(String),
    #[error("invalid or expired room token")]
    Invalid,
}

/// Not `Debug`, to keep the secret out of logs.
#[derive(Clone)]
pub struct RoomTokenKeys {
    encoding: EncodingKey,
    decoding: DecodingKey,
    ttl: Duration,
}

impl RoomTokenKeys {
    pub fn new(secret: &[u8], ttl: Duration) -> Self {
        Self {
            encoding: EncodingKey::from_secret(secret),
            decoding: DecodingKey::from_secret(secret),
            ttl,
        }
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    pub fn issue(&self, grant: RoomGrant) -> Result<(String, RoomClaims), RoomTokenError> {
        self.issue_at(grant, now_secs())
    }

    fn issue_at(&self, grant: RoomGrant, now: u64) -> Result<(String, RoomClaims), RoomTokenError> {
        let claims = RoomClaims {
            sub: grant.user_id,
            tid: grant.tenant_id.as_uuid(),
            room: grant.room,
            name: grant.display_name,
            role: grant.role,
            aud: AUDIENCE.to_owned(),
            iat: now,
            exp: now + self.ttl.as_secs(),
        };
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
            .map_err(|err| RoomTokenError::Issue(err.to_string()))?;
        Ok((token, claims))
    }

    pub fn verify(&self, token: &str) -> Result<RoomClaims, RoomTokenError> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = LEEWAY_SECS;
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["exp", "sub", "aud"]);
        let claims = decode::<RoomClaims>(token, &self.decoding, &validation)
            .map(|data| data.claims)
            .map_err(|_| RoomTokenError::Invalid)?;
        if !is_valid_room_name(&claims.room) {
            return Err(RoomTokenError::Invalid);
        }
        Ok(claims)
    }
}

/// Room names are 1–64 lowercase letters, digits and inner hyphens.
pub fn is_valid_room_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ROOM_NAME_LEN
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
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

    const SECRET: &[u8] = b"a-room-token-secret-that-is-32-bytes-or-more";

    fn keys() -> RoomTokenKeys {
        RoomTokenKeys::new(SECRET, Duration::from_secs(60))
    }

    fn grant(tenant_id: TenantId) -> RoomGrant {
        RoomGrant {
            user_id: Uuid::now_v7(),
            tenant_id,
            room: "physics-9a".into(),
            display_name: "Sara Khan".into(),
            role: LiveRole::Host,
        }
    }

    #[test]
    fn issues_and_verifies_room_tokens() {
        let tenant = TenantId::new();
        let (token, claims) = keys().issue(grant(tenant)).expect("issue");
        let verified = keys().verify(&token).expect("verify");
        assert_eq!(verified, claims);
        assert_eq!(verified.aud, AUDIENCE);
        assert_eq!(verified.room_key(), format!("{}/physics-9a", tenant));
        assert_eq!(verified.exp - verified.iat, 60);
    }

    #[test]
    fn rejects_expired_and_foreign_tokens() {
        let long_ago = now_secs() - 3_600;
        let (expired, _) = keys()
            .issue_at(grant(TenantId::new()), long_ago)
            .expect("issue");
        assert!(matches!(
            keys().verify(&expired),
            Err(RoomTokenError::Invalid)
        ));

        let (foreign, _) = RoomTokenKeys::new(
            b"some-other-secret-that-is-32-bytes-long!!",
            Duration::from_secs(60),
        )
        .issue(grant(TenantId::new()))
        .expect("issue");
        assert!(matches!(
            keys().verify(&foreign),
            Err(RoomTokenError::Invalid)
        ));
    }

    #[test]
    fn room_and_access_tokens_are_not_interchangeable() {
        // Even if an operator reused one secret for both, the audience keeps them apart.
        let access = mlms_auth::TokenKeys::new(SECRET, Duration::from_secs(900));
        let (access_token, _) = access
            .issue(Uuid::now_v7(), TenantId::new(), Uuid::now_v7())
            .expect("issue access");
        assert!(keys().verify(&access_token).is_err());

        let (room_token, _) = keys().issue(grant(TenantId::new())).expect("issue room");
        assert!(access.verify(&room_token).is_err());
    }

    #[test]
    fn validates_room_names() {
        for valid in ["a", "physics-9a", "2026-term-1"] {
            assert!(is_valid_room_name(valid), "{valid}");
        }
        let too_long = "a".repeat(65);
        for invalid in ["", "-a", "a-", "Physics", "a b", "a/b", too_long.as_str()] {
            assert!(!is_valid_room_name(invalid), "{invalid}");
        }
    }
}
