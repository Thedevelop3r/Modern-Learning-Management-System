//! FCM HTTP v1 transport. Android and web push tokens both register with
//! Firebase and so both go through this one sender — Firebase's web-push
//! integration issues an FCM token just like its Android SDK does.
//!
//! Not yet tested against `fcm.googleapis.com` with a real service
//! account. [`FcmSender::assertion`]
//! (the OAuth2 JWT-bearer assertion this signs to exchange for an access
//! token) is unit-tested with a real signature, verified against the
//! matching public key; the token exchange and the send itself are not.

use std::time::Duration;

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::{Deserialize, Serialize};

use crate::{PushError, PushMessage, TokenCache, now_secs};

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Google access tokens last an hour; refresh a little early.
const REFRESH_MARGIN: Duration = Duration::from_secs(120);

pub(crate) struct FcmSender {
    client: reqwest::Client,
    project_id: String,
    client_email: String,
    key: EncodingKey,
    token: TokenCache,
}

#[derive(Serialize)]
struct Assertion<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

impl FcmSender {
    pub(crate) fn new(
        client: reqwest::Client,
        project_id: String,
        client_email: String,
        private_key_pem: &str,
    ) -> Result<Self, PushError> {
        let key = EncodingKey::from_rsa_pem(private_key_pem.as_bytes()).map_err(PushError::new)?;
        Ok(Self {
            client,
            project_id,
            client_email,
            key,
            token: TokenCache::new(),
        })
    }

    /// Signs the OAuth2 JWT-bearer assertion Google's token endpoint
    /// exchanges for an access token. Pure local signing, no network —
    /// this is the piece the unit tests below exercise for real.
    fn assertion(&self) -> Result<String, PushError> {
        let now = now_secs() as i64;
        let claims = Assertion {
            iss: &self.client_email,
            scope: SCOPE,
            aud: TOKEN_URL,
            iat: now,
            exp: now + 3600,
        };
        encode(&Header::new(Algorithm::RS256), &claims, &self.key).map_err(PushError::new)
    }

    async fn fetch_access_token(&self) -> Result<(String, Duration), PushError> {
        let assertion = self.assertion()?;
        let response: TokenResponse = self
            .client
            .post(TOKEN_URL)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await
            .map_err(PushError::new)?
            .error_for_status()
            .map_err(PushError::new)?
            .json()
            .await
            .map_err(PushError::new)?;
        Ok((
            response.access_token,
            Duration::from_secs(response.expires_in),
        ))
    }

    pub(crate) async fn send(&self, message: &PushMessage) -> Result<(), PushError> {
        let access_token = self
            .token
            .get(REFRESH_MARGIN, || self.fetch_access_token())
            .await?;
        let body = serde_json::json!({
            "message": {
                "token": message.token,
                "notification": {
                    "title": message.title,
                    "body": message.body,
                },
            },
        });
        let response = self
            .client
            .post(format!(
                "https://fcm.googleapis.com/v1/projects/{}/messages:send",
                self.project_id
            ))
            .bearer_auth(access_token)
            .json(&body)
            .send()
            .await
            .map_err(PushError::new)?;
        if response.status().is_success() {
            return Ok(());
        }
        let status = response.status();
        let error_body = response
            .json::<serde_json::Value>()
            .await
            .unwrap_or_default();
        if is_unregistered_token(&error_body) {
            return Err(PushError::invalid_token(format!(
                "fcm: {status} UNREGISTERED"
            )));
        }
        let error_status = error_body
            .get("error")
            .and_then(|error| error.get("status"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        Err(PushError::new(format!("fcm: {status} {error_status}")))
    }
}

fn is_unregistered_token(body: &serde_json::Value) -> bool {
    body.get("error")
        .and_then(|error| error.get("details"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|details| {
            details.iter().any(|detail| {
                detail.get("@type").and_then(serde_json::Value::as_str)
                    == Some("type.googleapis.com/google.firebase.fcm.v1.FcmError")
                    && detail.get("errorCode").and_then(serde_json::Value::as_str)
                        == Some("UNREGISTERED")
            })
        })
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use jsonwebtoken::{DecodingKey, Validation, decode};

    use super::*;

    // A throwaway 2048-bit RSA test key, generated locally for this test
    // suite only (`openssl genpkey -algorithm RSA`) — never a real service
    // account credential, and never used outside this file.
    const TEST_KEY: &str = include_str!("../testdata/fcm_test_key.pem");
    const TEST_PUBLIC_KEY: &str = include_str!("../testdata/fcm_test_key_pub.pem");

    fn sender() -> FcmSender {
        FcmSender::new(
            reqwest::Client::new(),
            "test-project".into(),
            "svc@test-project.iam.gserviceaccount.com".into(),
            TEST_KEY,
        )
        .expect("well-formed test key")
    }

    #[test]
    fn only_fcm_unregistered_detail_marks_a_token_invalid() {
        assert!(is_unregistered_token(&serde_json::json!({
            "error": {"status": "NOT_FOUND", "details": [{
                "@type": "type.googleapis.com/google.firebase.fcm.v1.FcmError",
                "errorCode": "UNREGISTERED"
            }]}
        })));
        assert!(!is_unregistered_token(&serde_json::json!({
            "error": {"status": "NOT_FOUND"}
        })));
        assert!(!is_unregistered_token(&serde_json::json!({
            "error": {"status": "NOT_FOUND", "details": [{
                "@type": "type.googleapis.com/google.rpc.ErrorInfo",
                "reason": "NOT_FOUND"
            }]}
        })));
    }

    #[test]
    fn rejects_a_malformed_private_key() {
        assert!(
            FcmSender::new(
                reqwest::Client::new(),
                "p".into(),
                "e".into(),
                "not a pem key",
            )
            .is_err()
        );
    }

    /// Owned mirror of [`Assertion`], since `jsonwebtoken::decode` needs
    /// `DeserializeOwned` and `Assertion` borrows.
    #[derive(Deserialize)]
    struct DecodedAssertion {
        iss: String,
        scope: String,
        aud: String,
        iat: i64,
        exp: i64,
    }

    #[test]
    fn assertion_is_a_genuine_rs256_jwt_with_the_expected_claims() {
        let assertion = sender().assertion().expect("signs");

        // Real signature verification against the paired public key, not
        // just a shape check — this is what actually proves the RSA
        // signing path is correct.
        let decoding =
            DecodingKey::from_rsa_pem(TEST_PUBLIC_KEY.as_bytes()).expect("valid pub key");
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[TOKEN_URL]);
        validation.validate_exp = false;
        let claims = decode::<DecodedAssertion>(&assertion, &decoding, &validation)
            .expect("verifies")
            .claims;
        assert_eq!(claims.iss, "svc@test-project.iam.gserviceaccount.com");
        assert_eq!(claims.scope, SCOPE);
        assert_eq!(claims.aud, TOKEN_URL);
        assert!(claims.exp > claims.iat);

        // And the header carries the algorithm FCM/Google's token endpoint
        // requires.
        let header_json = URL_SAFE_NO_PAD
            .decode(assertion.split('.').next().expect("header segment"))
            .expect("base64url header");
        let header: serde_json::Value = serde_json::from_slice(&header_json).expect("json header");
        assert_eq!(header["alg"], "RS256");
    }
}
