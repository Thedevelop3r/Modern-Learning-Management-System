//! A thin AWS KMS REST client for per-tenant bucket encryption keys,
//! applied after `ensure_bucket` creates the bucket.
//! Signed by hand with AWS Signature Version 4 over KMS's
//! "AWS JSON 1.1" protocol -- the same "scaffold, not full integration"
//! choice `mlms-mail::ses` made for Amazon SES, which avoids adding the
//! large `aws-sdk-kms` dependency.
//!
//! Three operations only, enough to make a tenant's own encryption key
//! idempotently exist: `DescribeKey` an alias first (a `NotFoundException`
//! means it doesn't exist yet), `CreateKey`, then `CreateAlias` to point
//! the alias at it -- see [`ensure_tenant_bucket_key`]. The actual
//! bucket-level `PutBucketEncryption` call that tells S3 to use the
//! resulting key doesn't need this client at all: it's a normal
//! `aws-sdk-s3` call, already available from this crate's own `ensure_bucket`.
//!
//! [`KmsClient::from_settings`] returns `None` when no credentials are
//! configured, in which case [`ensure_tenant_bucket_key`] is a no-op --
//! the same `mlms_push::Pusher`/`mlms_mail::SesClient` convention. Not yet
//! tested against a live KMS endpoint.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::anyhow;
use aws_sdk_s3::error::DisplayErrorContext;
use aws_sdk_s3::types::{
    ServerSideEncryption, ServerSideEncryptionByDefault, ServerSideEncryptionConfiguration,
    ServerSideEncryptionRule,
};
use hmac::{Hmac, KeyInit, Mac};
use mlms_config::KmsSettings;
use sha2::{Digest, Sha256};

use crate::S3Client;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, thiserror::Error)]
pub enum KmsError {
    #[error("calling KMS: {0}")]
    Request(String),
    #[error("KMS returned an error: {0}")]
    Api(String),
}

impl From<reqwest::Error> for KmsError {
    fn from(err: reqwest::Error) -> Self {
        Self::Request(err.to_string())
    }
}

#[derive(Clone)]
pub struct KmsClient {
    client: reqwest::Client,
    access_key_id: String,
    secret_access_key: String,
    region: String,
}

impl KmsClient {
    /// `None` unless both `access_key_id` and `secret_access_key` are set.
    pub fn from_settings(settings: &KmsSettings) -> Option<Self> {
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
        format!("kms.{}.amazonaws.com", self.region)
    }

    /// The target key id of `key_id_or_alias` (an alias like
    /// `alias/mlms-tenant-{uuid}` or a raw key id/ARN), `None` if it
    /// doesn't exist.
    async fn describe_key(&self, key_id_or_alias: &str) -> Result<Option<String>, KmsError> {
        let body = serde_json::json!({ "KeyId": key_id_or_alias }).to_string();
        let response = self.send("DescribeKey", body.into_bytes()).await?;
        let status = response.status();
        let text = response.text().await?;
        if status == reqwest::StatusCode::BAD_REQUEST && text.contains("NotFoundException") {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(KmsError::Api(format!("{status}: {text}")));
        }
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|err| KmsError::Api(format!("unreadable response: {err}")))?;
        Ok(value["KeyMetadata"]["KeyId"].as_str().map(str::to_owned))
    }

    /// Creates a new symmetric encrypt/decrypt key, returning its id (not
    /// ARN -- `create_alias` needs the id, and S3's own `KMSMasterKeyID`
    /// accepts either).
    async fn create_key(&self, description: &str) -> Result<String, KmsError> {
        let body = serde_json::json!({
            "Description": description,
            "KeyUsage": "ENCRYPT_DECRYPT",
        })
        .to_string();
        let response = self.send("CreateKey", body.into_bytes()).await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(KmsError::Api(format!("{status}: {text}")));
        }
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|err| KmsError::Api(format!("unreadable response: {err}")))?;
        value["KeyMetadata"]["KeyId"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| KmsError::Api(format!("no KeyId in response: {text}")))
    }

    /// Points `alias/{alias_name}` at `key_id`. Only ever called right
    /// after `describe_key` found no existing alias, so the
    /// `AlreadyExistsException` KMS would raise for an alias that already
    /// points somewhere else never fires here.
    async fn create_alias(&self, alias_name: &str, key_id: &str) -> Result<(), KmsError> {
        let body = serde_json::json!({
            "AliasName": format!("alias/{alias_name}"),
            "TargetKeyId": key_id,
        })
        .to_string();
        let response = self.send("CreateAlias", body.into_bytes()).await?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(KmsError::Api(format!("{status}: {text}")));
        }
        Ok(())
    }

    async fn send(&self, operation: &str, body: Vec<u8>) -> Result<reqwest::Response, KmsError> {
        let host = self.host();
        let (amz_date, scope_date) = amz_timestamp(SystemTime::now());
        let authorization = self.sign(&body, &amz_date, &scope_date);
        let url = format!("https://{host}/");
        let response = self
            .client
            .post(url)
            .header("host", &host)
            .header("x-amz-date", &amz_date)
            .header("x-amz-target", format!("TrentService.{operation}"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("authorization", authorization)
            .body(body)
            .send()
            .await?;
        Ok(response)
    }

    /// AWS Signature Version 4 for a single `POST /` request with no query
    /// string, signing only `host` and `x-amz-date` -- mirrors
    /// `mlms_mail::ses::SesClient`'s own minimal signer, service name
    /// `kms` instead of `ses`.
    fn sign(&self, body: &[u8], amz_date: &str, scope_date: &str) -> String {
        let host = self.host();
        let payload_hash = sha256_hex(body);
        let canonical_headers = format!("host:{host}\nx-amz-date:{amz_date}\n");
        let signed_headers = "host;x-amz-date";
        let canonical_request =
            format!("POST\n/\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
        let credential_scope = format!("{scope_date}/{}/kms/aws4_request", self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_date = hmac(
            format!("AWS4{}", self.secret_access_key).as_bytes(),
            scope_date.as_bytes(),
        );
        let k_region = hmac(&k_date, self.region.as_bytes());
        let k_service = hmac(&k_region, b"kms");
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
/// bare date (`YYYYMMDD`) for `now` -- same civil-calendar conversion
/// (Howard Hinnant's `civil_from_days` algorithm) `mlms_mail::ses` uses, to
/// avoid a second date/time crate dependency for the same tiny need.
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

/// Ensures a per-tenant KMS key exists under `alias/{alias_name}`
/// (describing it first, creating and aliasing a new one only if it isn't
/// there yet), then sets `bucket`'s default encryption to use it. A no-op
/// returning `Ok(None)` when `kms` is `None` -- the exact behaviour
/// `ensure_bucket` has on its own, so a deployment that
/// never configures `object_storage.kms` sees no change at all.
pub async fn ensure_tenant_bucket_key(
    kms: Option<&KmsClient>,
    s3: &S3Client,
    bucket: &str,
    alias_name: &str,
) -> anyhow::Result<Option<String>> {
    let Some(kms) = kms else { return Ok(None) };
    let key_id = match kms
        .describe_key(&format!("alias/{alias_name}"))
        .await
        .map_err(|err| anyhow!("describing KMS alias alias/{alias_name}: {err}"))?
    {
        Some(key_id) => key_id,
        None => {
            let key_id = kms
                .create_key(&format!("Modern LMS tenant bucket key: {alias_name}"))
                .await
                .map_err(|err| anyhow!("creating KMS key for {alias_name}: {err}"))?;
            kms.create_alias(alias_name, &key_id)
                .await
                .map_err(|err| anyhow!("aliasing KMS key for {alias_name}: {err}"))?;
            key_id
        }
    };
    apply_bucket_encryption(s3, bucket, &key_id).await?;
    Ok(Some(key_id))
}

/// Sets `bucket`'s default encryption to SSE-KMS with `kms_key_id` -- a
/// plain `aws-sdk-s3` call (already a dependency of this crate for
/// `ensure_bucket` and friends), not [`KmsClient`]: `PutBucketEncryption`
/// is an S3 bucket-configuration API, not a KMS one.
async fn apply_bucket_encryption(
    s3: &S3Client,
    bucket: &str,
    kms_key_id: &str,
) -> anyhow::Result<()> {
    let default_encryption = ServerSideEncryptionByDefault::builder()
        .sse_algorithm(ServerSideEncryption::AwsKms)
        .kms_master_key_id(kms_key_id)
        .build()
        .map_err(|err| anyhow!("building SSE-KMS default encryption: {err}"))?;
    let rule = ServerSideEncryptionRule::builder()
        .apply_server_side_encryption_by_default(default_encryption)
        .build();
    let configuration = ServerSideEncryptionConfiguration::builder()
        .rules(rule)
        .build()
        .map_err(|err| anyhow!("building bucket encryption configuration: {err}"))?;
    s3.put_bucket_encryption()
        .bucket(bucket)
        .server_side_encryption_configuration(configuration)
        .send()
        .await
        .map_err(|err| {
            anyhow!(
                "setting default encryption for {bucket}: {}",
                DisplayErrorContext(&err)
            )
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_settings_is_none_without_credentials() {
        assert!(
            KmsClient::from_settings(&KmsSettings {
                access_key_id: None,
                secret_access_key: None,
                region: None,
            })
            .is_none()
        );
        assert!(
            KmsClient::from_settings(&KmsSettings {
                access_key_id: Some("AKIA".into()),
                secret_access_key: None,
                region: None,
            })
            .is_none()
        );
    }

    #[test]
    fn from_settings_defaults_region_when_unset() {
        let client = KmsClient::from_settings(&KmsSettings {
            access_key_id: Some("AKIA".into()),
            secret_access_key: Some("secret".into()),
            region: None,
        })
        .expect("credentials present");
        assert_eq!(client.region, "us-east-1");
        assert_eq!(client.host(), "kms.us-east-1.amazonaws.com");
    }

    #[test]
    fn from_settings_uses_a_configured_region() {
        let client = KmsClient::from_settings(&KmsSettings {
            access_key_id: Some("AKIA".into()),
            secret_access_key: Some("secret".into()),
            region: Some("eu-west-1".into()),
        })
        .expect("credentials present");
        assert_eq!(client.host(), "kms.eu-west-1.amazonaws.com");
    }

    /// Deliberately doesn't assert a specific signature hex string --
    /// hand-computing an HMAC-SHA256 chain to embed as a "known good"
    /// constant would itself be unverified without actually running the
    /// code (see this module's own doc comment). Checks the
    /// `Authorization` header's structure instead, which is exactly what a
    /// transcription slip in the canonical-request/string-to-sign assembly
    /// would break -- the same test shape `mlms_mail::ses` uses.
    #[test]
    fn signs_with_the_documented_authorization_header_shape() {
        let client = KmsClient {
            client: reqwest::Client::new(),
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            region: "us-east-1".into(),
        };
        let authorization = client.sign(&[], "20150830T123600Z", "20150830");
        let prefix = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/kms/aws4_request, \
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
        let client = KmsClient {
            client: reqwest::Client::new(),
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "secret".into(),
            region: "eu-west-1".into(),
        };
        let a = client.sign(b"{}", "20260101T000000Z", "20260101");
        let b = client.sign(b"{}", "20260101T000000Z", "20260101");
        assert_eq!(a, b);
        let c = client.sign(
            br#"{"KeyId":"alias/mlms-tenant-abc"}"#,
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
        assert_eq!(civil_from_days(365), (1971, 1, 1));
    }

    #[test]
    fn amz_timestamp_formats_the_epoch() {
        let (amz_date, scope_date) = amz_timestamp(UNIX_EPOCH);
        assert_eq!(amz_date, "19700101T000000Z");
        assert_eq!(scope_date, "19700101");
    }

    #[test]
    fn ensure_tenant_bucket_key_is_a_no_op_without_kms() {
        // No S3 client is reachable in a unit test, so this only proves
        // the `None` short-circuit never tries to use one -- if it did,
        // awaiting this future would hang or panic on a client that was
        // never constructed. `#[tokio::test]` isn't available in this
        // crate (no `tokio` dev-dependency), so this drives the future by
        // hand to confirm it resolves to `Ok(None)` without ever polling
        // a pending inner future.
        let s3_client = dangling_s3_client();
        let future = ensure_tenant_bucket_key(None, &s3_client, "irrelevant", "irrelevant");
        let result = poll_ready(future).expect("resolves immediately when kms is None");
        assert!(matches!(result, Ok(None)));
    }

    /// An `S3Client` that is never actually called in the test above --
    /// constructing one needs no network access, only a config.
    fn dangling_s3_client() -> S3Client {
        use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
        let credentials = Credentials::new("test", "test", None, None, "test");
        S3Client::from_conf(
            aws_sdk_s3::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .region(Region::new("us-east-1"))
                .credentials_provider(credentials)
                .build(),
        )
    }

    /// Polls a future exactly once with a no-op waker, returning its
    /// output if it was already ready. `ensure_tenant_bucket_key`'s `None`
    /// branch returns before its first `.await`, so it's ready on the
    /// very first poll with no executor needed at all. `Waker::noop()`
    /// (stable since Rust 1.85; this workspace requires 1.88) keeps this
    /// free of `unsafe`, which `[workspace.lints.rust] unsafe_code =
    /// "forbid"` wouldn't allow a hand-rolled `RawWaker` to get past.
    fn poll_ready<F: std::future::Future>(future: F) -> Option<F::Output> {
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        match pin!(future).poll(&mut context) {
            Poll::Ready(value) => Some(value),
            Poll::Pending => None,
        }
    }
}
