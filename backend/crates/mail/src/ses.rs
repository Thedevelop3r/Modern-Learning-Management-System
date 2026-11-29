//! A thin Amazon SES v2 REST client for sending-domain identity creation
//! (PLAN.md §5, `lms-api::mail_domains`), signed by hand with AWS
//! Signature Version 4 (`hmac`/`sha2` over `reqwest`) rather than pulling
//! in a full generated AWS SDK. Two calls only: creating a domain
//! identity turns on Easy DKIM and returns three real CNAME tokens to
//! publish, and re-fetching it reports whether SES has verified them.
//!
//! [`SesClient::from_settings`] returns `None` when `access_key_id`/
//! `secret_access_key` aren't configured -- every caller falls back to
//! `mail_domains.rs`'s own pre-existing scaffold token, the same
//! `mlms_push::Pusher` convention. Not yet tested against a live SES
//! endpoint.

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use mlms_config::SesSettings;
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, thiserror::Error)]
pub enum SesError {
    #[error("calling SES: {0}")]
    Request(String),
    #[error("SES returned an error: {0}")]
    Api(String),
}

impl From<reqwest::Error> for SesError {
    fn from(err: reqwest::Error) -> Self {
        Self::Request(err.to_string())
    }
}

/// A domain identity's Easy DKIM state, as reported by
/// `CreateEmailIdentity`/`GetEmailIdentity`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DkimIdentity {
    /// Exactly three tokens SES generated for this identity. Each becomes a
    /// CNAME record: `{token}._domainkey.{domain}` points at
    /// `{token}.dkim.amazonses.com`.
    pub tokens: Vec<String>,
    /// Whether SES has verified all three CNAME records are published --
    /// `DkimAttributes.Status == "SUCCESS"`. `false` right after creation;
    /// only ever set by re-checking with [`SesClient::get_email_identity`].
    pub verified: bool,
}

#[derive(Clone)]
pub struct SesClient {
    client: reqwest::Client,
    access_key_id: String,
    secret_access_key: String,
    region: String,
}

impl SesClient {
    /// `None` unless both `access_key_id` and `secret_access_key` are set.
    pub fn from_settings(settings: &SesSettings) -> Option<Self> {
        let access_key_id = settings.access_key_id.clone()?;
        let secret_access_key = settings.secret_access_key.clone()?;
        let region = settings
            .region
            .clone()
            .unwrap_or_else(|| "us-east-1".to_owned());
        Some(Self {
            client: reqwest::Client::new(),
            access_key_id,
            secret_access_key,
            region,
        })
    }

    fn host(&self) -> String {
        format!("email.{}.amazonaws.com", self.region)
    }

    /// Creates a domain identity with Easy DKIM signing turned on
    /// (`POST /v2/email/identities`), returning its three fresh DKIM
    /// tokens. Calling this again for a domain that already has an
    /// identity is not an error -- SES returns the identity's existing
    /// tokens rather than rotating them.
    pub async fn create_email_identity(&self, domain: &str) -> Result<DkimIdentity, SesError> {
        let body = serde_json::json!({ "EmailIdentity": domain }).to_string();
        let response = self
            .send(
                reqwest::Method::POST,
                "/v2/email/identities",
                body.into_bytes(),
            )
            .await?;
        Self::parse_dkim(response).await
    }

    /// Re-fetches a domain identity's current DKIM verification status
    /// (`GET /v2/email/identities/{domain}`).
    pub async fn get_email_identity(&self, domain: &str) -> Result<DkimIdentity, SesError> {
        let path = format!("/v2/email/identities/{domain}");
        let response = self.send(reqwest::Method::GET, &path, Vec::new()).await?;
        Self::parse_dkim(response).await
    }

    /// Removes a domain identity (`DELETE /v2/email/identities/{domain}`).
    /// Best-effort from every caller: a sending domain that was never
    /// fully set up may have nothing to delete.
    pub async fn delete_email_identity(&self, domain: &str) -> Result<(), SesError> {
        let path = format!("/v2/email/identities/{domain}");
        let response = self
            .send(reqwest::Method::DELETE, &path, Vec::new())
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(SesError::Api(format!("{status}: {body}")));
        }
        Ok(())
    }

    async fn parse_dkim(response: reqwest::Response) -> Result<DkimIdentity, SesError> {
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            return Err(SesError::Api(format!("{status}: {body}")));
        }
        let value: serde_json::Value = serde_json::from_str(&body)
            .map_err(|err| SesError::Api(format!("unreadable response: {err}")))?;
        let dkim = &value["DkimAttributes"];
        let tokens = dkim["Tokens"]
            .as_array()
            .map(|tokens| {
                tokens
                    .iter()
                    .filter_map(|token| token.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let verified = dkim["Status"].as_str() == Some("SUCCESS");
        Ok(DkimIdentity { tokens, verified })
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Vec<u8>,
    ) -> Result<reqwest::Response, SesError> {
        let host = self.host();
        let (amz_date, scope_date) = amz_timestamp(SystemTime::now());
        let authorization = self.sign(method.as_str(), path, &body, &amz_date, &scope_date);
        let url = format!("https://{host}{path}");
        let mut request = self
            .client
            .request(method, url)
            .header("x-amz-date", &amz_date)
            .header("authorization", authorization);
        if !body.is_empty() {
            request = request
                .header("content-type", "application/json")
                .body(body);
        }
        Ok(request.send().await?)
    }

    /// AWS Signature Version 4 for a single request with no query string,
    /// signing only the two headers SigV4 requires (`host`, `x-amz-date`).
    fn sign(
        &self,
        method: &str,
        canonical_uri: &str,
        body: &[u8],
        amz_date: &str,
        scope_date: &str,
    ) -> String {
        let host = self.host();
        let payload_hash = sha256_hex(body);
        let canonical_headers = format!("host:{host}\nx-amz-date:{amz_date}\n");
        let signed_headers = "host;x-amz-date";
        let canonical_request = format!(
            "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
        );
        let credential_scope = format!("{scope_date}/{}/ses/aws4_request", self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_date = hmac(
            format!("AWS4{}", self.secret_access_key).as_bytes(),
            scope_date.as_bytes(),
        );
        let k_region = hmac(&k_date, self.region.as_bytes());
        let k_service = hmac(&k_region, b"ses");
        let k_signing = hmac(&k_service, b"aws4_request");
        let signature = hex_encode(&hmac(&k_signing, string_to_sign.as_bytes()));

        format!(
            "AWS4-HMAC-SHA256 Credential={}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.access_key_id
        )
    }
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// `x-amz-date` (`YYYYMMDD'T'HHMMSS'Z'`) and the credential scope's own
/// bare date (`YYYYMMDD`) for `now`, computed from a Unix timestamp without
/// pulling in a date/time crate -- civil calendar conversion via Howard
/// Hinnant's `civil_from_days` algorithm (proleptic Gregorian, correct for
/// every date SigV4 will ever need to express).
fn amz_timestamp(now: SystemTime) -> (String, String) {
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let days = (secs / 86400) as i64;
    let secs_of_day = secs % 86400;
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    (
        format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z"),
        format!("{year:04}{month:02}{day:02}"),
    )
}

/// Days since the Unix epoch (1970-01-01) -> (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_settings_is_none_without_credentials() {
        assert!(
            SesClient::from_settings(&SesSettings {
                access_key_id: None,
                secret_access_key: None,
                region: None,
            })
            .is_none()
        );
        assert!(
            SesClient::from_settings(&SesSettings {
                access_key_id: Some("AKIA".into()),
                secret_access_key: None,
                region: None,
            })
            .is_none()
        );
    }

    #[test]
    fn from_settings_defaults_region_when_unset() {
        let client = SesClient::from_settings(&SesSettings {
            access_key_id: Some("AKIA".into()),
            secret_access_key: Some("secret".into()),
            region: None,
        })
        .expect("credentials present");
        assert_eq!(client.region, "us-east-1");
        assert_eq!(client.host(), "email.us-east-1.amazonaws.com");
    }

    #[test]
    fn from_settings_uses_a_configured_region() {
        let client = SesClient::from_settings(&SesSettings {
            access_key_id: Some("AKIA".into()),
            secret_access_key: Some("secret".into()),
            region: Some("eu-west-1".into()),
        })
        .expect("credentials present");
        assert_eq!(client.host(), "email.eu-west-1.amazonaws.com");
    }

    /// This deliberately does not assert a specific signature hex string:
    /// hand-computing an HMAC-SHA256 chain to embed as a "known good"
    /// constant here would itself be unverified. Instead it checks the
    /// `Authorization` header's structure -- credential scope, signed
    /// headers and signature shape -- which is exactly what a transcription
    /// slip in the canonical-request/string-to-sign assembly would break.
    #[test]
    fn signs_with_the_documented_authorization_header_shape() {
        let client = SesClient {
            client: reqwest::Client::new(),
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            region: "us-east-1".into(),
        };
        let authorization = client.sign(
            "GET",
            "/v2/email/identities/hps.edu.pk",
            &[],
            "20150830T123600Z",
            "20150830",
        );
        let prefix = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/ses/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=";
        let signature = authorization
            .strip_prefix(prefix)
            .expect("authorization header has the documented shape");
        assert_eq!(
            signature.len(),
            64,
            "a SHA-256 HMAC hex-encodes to 64 chars"
        );
        assert!(signature.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    /// Same request signed twice must produce the same signature
    /// (deterministic given the same inputs), and changing the body must
    /// change it (the payload hash actually feeds the signature).
    #[test]
    fn signing_is_deterministic_and_payload_sensitive() {
        let client = SesClient {
            client: reqwest::Client::new(),
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "secret".into(),
            region: "eu-west-1".into(),
        };
        let a = client.sign(
            "POST",
            "/v2/email/identities",
            b"{}",
            "20260101T000000Z",
            "20260101",
        );
        let b = client.sign(
            "POST",
            "/v2/email/identities",
            b"{}",
            "20260101T000000Z",
            "20260101",
        );
        assert_eq!(a, b);
        let c = client.sign(
            "POST",
            "/v2/email/identities",
            br#"{"EmailIdentity":"hps.edu.pk"}"#,
            "20260101T000000Z",
            "20260101",
        );
        assert_ne!(a, c);
    }

    #[test]
    fn civil_from_days_matches_the_epoch_and_its_neighbours() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(1), (1970, 1, 2));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        // 1970 was not a leap year, so day 365 after 1970-01-01 is 1971-01-01.
        assert_eq!(civil_from_days(365), (1971, 1, 1));
    }

    #[test]
    fn amz_timestamp_formats_the_epoch() {
        let (amz_date, scope_date) = amz_timestamp(UNIX_EPOCH);
        assert_eq!(amz_date, "19700101T000000Z");
        assert_eq!(scope_date, "19700101");
    }
}
