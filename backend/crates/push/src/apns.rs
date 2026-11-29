//! APNs HTTP/2 provider API transport (iOS).
//!
//! Never exercised against `api.push.apple.com`/`api.sandbox.push.apple.com`
//! in this project's history — no sandbox has ever had a real `.p8` auth
//! key. [`ApnsSender::sign`] (the ES256 provider token this signs) is
//! unit-tested with a real signature, verified against the matching public
//! key; the send itself is not.

use std::time::Duration;

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::Serialize;

use crate::{PushError, PushMessage, TokenCache, now_secs};

/// Apple accepts a provider token for up to an hour; refresh well before
/// that so no request is ever signed with one Apple has started rejecting.
const TOKEN_TTL: Duration = Duration::from_secs(30 * 60);
const REFRESH_MARGIN: Duration = Duration::from_secs(60);

pub(crate) struct ApnsSender {
    client: reqwest::Client,
    endpoint: &'static str,
    topic: String,
    key_id: String,
    team_id: String,
    key: EncodingKey,
    token: TokenCache,
}

#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    iat: i64,
}

#[derive(Serialize)]
struct Payload<'a> {
    aps: Aps<'a>,
}

#[derive(Serialize)]
struct Aps<'a> {
    alert: Alert<'a>,
    sound: &'a str,
}

#[derive(Serialize)]
struct Alert<'a> {
    title: &'a str,
    body: &'a str,
}

impl ApnsSender {
    pub(crate) fn new(
        client: reqwest::Client,
        team_id: String,
        key_id: String,
        private_key_pem: &str,
        topic: String,
        sandbox: bool,
    ) -> Result<Self, PushError> {
        let key = EncodingKey::from_ec_pem(private_key_pem.as_bytes()).map_err(PushError::new)?;
        Ok(Self {
            client,
            endpoint: if sandbox {
                "https://api.sandbox.push.apple.com"
            } else {
                "https://api.push.apple.com"
            },
            topic,
            key_id,
            team_id,
            key,
            token: TokenCache::new(),
        })
    }

    /// Signs the ES256 provider token APNs' `authorization` header carries.
    /// Pure local signing, no network — this is the piece the unit tests
    /// below exercise for real.
    fn sign(&self) -> Result<String, PushError> {
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.key_id.clone());
        let claims = Claims {
            iss: &self.team_id,
            iat: now_secs() as i64,
        };
        encode(&header, &claims, &self.key).map_err(PushError::new)
    }

    async fn provider_token(&self) -> Result<String, PushError> {
        self.token
            .get(REFRESH_MARGIN, || async { Ok((self.sign()?, TOKEN_TTL)) })
            .await
    }

    pub(crate) async fn send(&self, message: &PushMessage) -> Result<(), PushError> {
        let provider_token = self.provider_token().await?;
        let payload = Payload {
            aps: Aps {
                alert: Alert {
                    title: &message.title,
                    body: &message.body,
                },
                sound: "default",
            },
        };
        let response = self
            .client
            .post(format!("{}/3/device/{}", self.endpoint, message.token))
            .bearer_auth(provider_token)
            .header("apns-topic", &self.topic)
            .header("apns-push-type", "alert")
            .json(&payload)
            .send()
            .await
            .map_err(PushError::new)?;
        if response.status().is_success() {
            return Ok(());
        }
        // APNs reports a token it will never accept again as 410 Gone with
        // reason `Unregistered` (the device unregistered for remote
        // notifications), or 400 with reason `BadDeviceToken` (malformed, or
        // for the wrong environment/topic) -- both permanent, unlike a
        // credential or provider-outage failure.
        let status = response.status();
        let reason = response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|body| body.get("reason")?.as_str().map(str::to_owned))
            .unwrap_or_default();
        if status.as_u16() == 410 || reason == "BadDeviceToken" {
            return Err(PushError::invalid_token(format!("apns: {status} {reason}")));
        }
        Err(PushError::new(format!("apns: {status} {reason}")))
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use jsonwebtoken::{DecodingKey, Validation, decode};
    use serde::Deserialize;

    use super::*;

    // A throwaway P-256 test key, generated locally for this test suite
    // only (`openssl ecparam -genkey -name prime256v1` + `pkcs8 -topk8`) —
    // never a real Apple auth key, and never used outside this file.
    const TEST_KEY: &str = include_str!("../testdata/apns_test_key.pem");
    const TEST_PUBLIC_KEY: &str = include_str!("../testdata/apns_test_key_pub.pem");

    fn sender() -> ApnsSender {
        ApnsSender::new(
            reqwest::Client::new(),
            "TEAMID1234".into(),
            "KEYID5678".into(),
            TEST_KEY,
            "com.modernlms.app".into(),
            true,
        )
        .expect("well-formed test key")
    }

    #[test]
    fn rejects_a_malformed_private_key() {
        assert!(
            ApnsSender::new(
                reqwest::Client::new(),
                "t".into(),
                "k".into(),
                "not a pem key",
                "topic".into(),
                true,
            )
            .is_err()
        );
    }

    #[test]
    fn sandbox_flag_selects_the_sandbox_endpoint() {
        assert_eq!(sender().endpoint, "https://api.sandbox.push.apple.com");
        let production = ApnsSender::new(
            reqwest::Client::new(),
            "TEAMID1234".into(),
            "KEYID5678".into(),
            TEST_KEY,
            "com.modernlms.app".into(),
            false,
        )
        .expect("well-formed test key");
        assert_eq!(production.endpoint, "https://api.push.apple.com");
    }

    #[derive(Deserialize)]
    struct DecodedClaims {
        iss: String,
        iat: i64,
    }

    #[test]
    fn provider_token_is_a_genuine_es256_jwt_with_the_expected_claims() {
        let token = sender().sign().expect("signs");

        // Real signature verification against the paired public key, not
        // just a shape check — this is what actually proves the ECDSA
        // signing path is correct.
        let decoding = DecodingKey::from_ec_pem(TEST_PUBLIC_KEY.as_bytes()).expect("valid pub key");
        let mut validation = Validation::new(Algorithm::ES256);
        validation.validate_exp = false;
        validation.validate_aud = false;
        // APNs' claims are just `iss`/`iat` — no `exp` — so don't require
        // one to be present either.
        validation.required_spec_claims.clear();
        let claims = decode::<DecodedClaims>(&token, &decoding, &validation)
            .expect("verifies")
            .claims;
        assert_eq!(claims.iss, "TEAMID1234");
        assert!(claims.iat > 0);

        // And the header carries the algorithm and key id APNs requires.
        let header_json = URL_SAFE_NO_PAD
            .decode(token.split('.').next().expect("header segment"))
            .expect("base64url header");
        let header: serde_json::Value = serde_json::from_slice(&header_json).expect("json header");
        assert_eq!(header["alg"], "ES256");
        assert_eq!(header["kid"], "KEYID5678");
    }
}
