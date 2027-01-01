//! AWS Signature Version 4 (SigV4) request and query-string presigned URL
//! signing.
//!
//! Shared by the in-house S3 client and tested directly against published
//! AWS SigV4 test vectors.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use reqwest::header::{HeaderName, HeaderValue};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// Static AWS-style access credentials.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// SHA-256 hex digest of an empty payload.
pub const EMPTY_PAYLOAD_SHA256: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Payload hash value used for query-string presigned URLs.
pub const UNSIGNED_PAYLOAD: &str = "UNSIGNED-PAYLOAD";

/// Signs an outgoing [`reqwest::Request`] in place using AWS Signature Version 4.
///
/// Sets `host`, `x-amz-date`, `x-amz-content-sha256`, and `authorization`.
pub fn sign_request(
    req: &mut reqwest::Request,
    creds: &Credentials,
    region: &str,
    service: &str,
    payload_bytes: &[u8],
) {
    sign_request_at(req, creds, region, service, payload_bytes, SystemTime::now());
}

/// Deterministic version of [`sign_request`] taking an explicit timestamp.
pub fn sign_request_at(
    req: &mut reqwest::Request,
    creds: &Credentials,
    region: &str,
    service: &str,
    payload_bytes: &[u8],
    now: SystemTime,
) {
    let (amz_date, scope_date) = amz_timestamp(now);
    let payload_hash = sha256_hex(payload_bytes);
    let host = host_header(req.url());

    if let Ok(v) = HeaderValue::from_str(&host) {
        req.headers_mut().insert(reqwest::header::HOST, v);
    }
    if let Ok(v) = HeaderValue::from_str(&amz_date) {
        req.headers_mut()
            .insert(HeaderName::from_static("x-amz-date"), v);
    }
    if let Ok(v) = HeaderValue::from_str(&payload_hash) {
        req.headers_mut()
            .insert(HeaderName::from_static("x-amz-content-sha256"), v);
    }

    let mut headers_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, value) in req.headers() {
        let lower = name.as_str().to_ascii_lowercase();
        if let Ok(val) = value.to_str() {
            headers_map
                .entry(lower)
                .or_default()
                .push(collapse_whitespace(val));
        }
    }

    let method = req.method().as_str();
    let canonical_uri = canonical_uri_path(req.url().path());
    let canonical_query = canonical_query_from_url(req.url());

    let authorization = build_authorization_header(
        method,
        &canonical_uri,
        &canonical_query,
        &headers_map,
        &payload_hash,
        creds,
        region,
        service,
        &amz_date,
        &scope_date,
    );

    if let Ok(v) = HeaderValue::from_str(&authorization) {
        req.headers_mut().insert(reqwest::header::AUTHORIZATION, v);
    }
}

/// Generates a SigV4 query-string presigned URL valid for `expires`.
///
/// Any `extra_signed_headers` (such as `content-type` for presigned uploads)
/// are included in `X-Amz-SignedHeaders` and the canonical request so the
/// caller must send those exact header values.
pub fn presign_url(
    method: &str,
    url: &reqwest::Url,
    creds: &Credentials,
    region: &str,
    service: &str,
    expires: Duration,
    extra_signed_headers: &[(&str, &str)],
) -> reqwest::Url {
    presign_url_at(
        method,
        url,
        creds,
        region,
        service,
        expires,
        extra_signed_headers,
        SystemTime::now(),
    )
}

/// Deterministic version of [`presign_url`] taking an explicit timestamp.
#[allow(clippy::too_many_arguments)]
pub fn presign_url_at(
    method: &str,
    url: &reqwest::Url,
    creds: &Credentials,
    region: &str,
    service: &str,
    expires: Duration,
    extra_signed_headers: &[(&str, &str)],
    now: SystemTime,
) -> reqwest::Url {
    let (amz_date, scope_date) = amz_timestamp(now);
    let credential_scope = format!("{scope_date}/{region}/{service}/aws4_request");
    let credential = format!("{}/{credential_scope}", creds.access_key_id);
    let expires_secs = expires.as_secs().clamp(1, 604_800).to_string();

    let mut headers_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    headers_map.insert("host".to_owned(), vec![host_header(url)]);
    for (k, v) in extra_signed_headers {
        headers_map
            .entry(k.to_ascii_lowercase())
            .or_default()
            .push(collapse_whitespace(v));
    }

    let (canonical_headers, signed_headers) = format_canonical_headers(&headers_map);

    let mut query_params: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    query_params.push(("X-Amz-Algorithm".to_owned(), "AWS4-HMAC-SHA256".to_owned()));
    query_params.push(("X-Amz-Credential".to_owned(), credential));
    query_params.push(("X-Amz-Date".to_owned(), amz_date.clone()));
    query_params.push(("X-Amz-Expires".to_owned(), expires_secs));
    query_params.push(("X-Amz-SignedHeaders".to_owned(), signed_headers));

    let canonical_query = encode_and_sort_query(&query_params);
    let canonical_uri = canonical_uri_path(url.path());

    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{}\n{UNSIGNED_PAYLOAD}",
        headers_map.keys().cloned().collect::<Vec<_>>().join(";")
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let signature = compute_signature(
        &creds.secret_access_key,
        &scope_date,
        region,
        service,
        &string_to_sign,
    );

    let mut signed_url = url.clone();
    signed_url.set_query(Some(&format!(
        "{canonical_query}&X-Amz-Signature={signature}"
    )));
    signed_url
}

#[allow(clippy::too_many_arguments)]
fn build_authorization_header(
    method: &str,
    canonical_uri: &str,
    canonical_query: &str,
    headers_map: &BTreeMap<String, Vec<String>>,
    payload_hash: &str,
    creds: &Credentials,
    region: &str,
    service: &str,
    amz_date: &str,
    scope_date: &str,
) -> String {
    let (canonical_headers, signed_headers) = format_canonical_headers(headers_map);
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let credential_scope = format!("{scope_date}/{region}/{service}/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let signature = compute_signature(
        &creds.secret_access_key,
        scope_date,
        region,
        service,
        &string_to_sign,
    );
    format!(
        "AWS4-HMAC-SHA256 Credential={}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}",
        creds.access_key_id
    )
}

fn format_canonical_headers(headers_map: &BTreeMap<String, Vec<String>>) -> (String, String) {
    let mut canonical = String::new();
    let mut names = Vec::with_capacity(headers_map.len());
    for (name, values) in headers_map {
        canonical.push_str(name);
        canonical.push(':');
        canonical.push_str(&values.join(","));
        canonical.push('\n');
        names.push(name.as_str());
    }
    (canonical, names.join(";"))
}

fn compute_signature(
    secret_access_key: &str,
    scope_date: &str,
    region: &str,
    service: &str,
    string_to_sign: &str,
) -> String {
    let k_date = hmac_sha256(
        format!("AWS4{secret_access_key}").as_bytes(),
        scope_date.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    hex_encode(&hmac_sha256(&k_signing, string_to_sign.as_bytes()))
}

fn host_header(url: &reqwest::Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

fn canonical_uri_path(path: &str) -> String {
    if path.is_empty() {
        return "/".to_owned();
    }
    // Re-encode each segment per AWS SigV4 rules (preserve `/`, encode everything
    // except RFC 3986 unreserved characters). Decode percent-encoded bytes first
    // so already-encoded paths are not double-encoded.
    let decoded = percent_decode(path);
    aws_uri_encode(&decoded, false)
}

fn canonical_query_from_url(url: &reqwest::Url) -> String {
    let params: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    encode_and_sort_query(&params)
}

fn encode_and_sort_query(params: &[(String, String)]) -> String {
    let mut encoded: Vec<(String, String)> = params
        .iter()
        .map(|(k, v)| (aws_uri_encode(k, true), aws_uri_encode(v, true)))
        .collect();
    encoded.sort();
    encoded
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// Percent-encodes a UTF-8 string according to AWS SigV4 URI encoding rules
/// (RFC 3986 unreserved characters `A-Z a-z 0-9 - _ . ~` pass through).
pub(crate) fn aws_uri_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let is_unreserved = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~')
            || (!encode_slash && *byte == b'/');
        if is_unreserved {
            out.push(*byte as char);
        } else {
            out.push('%');
            out.push(HEX_UPPER[(byte >> 4) as usize] as char);
            out.push(HEX_UPPER[(byte & 0x0F) as usize] as char);
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn collapse_whitespace(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut prev_space = false;
    for ch in value.trim().chars() {
        if ch.is_ascii_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    #[allow(clippy::expect_used)]
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().into()
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_LOWER[(b >> 4) as usize] as char);
        out.push(HEX_LOWER[(b & 0x0F) as usize] as char);
    }
    out
}

/// Formats `now` as `(YYYYMMDDTHHMMSSZ, YYYYMMDD)` in UTC.
pub(crate) fn amz_timestamp(now: SystemTime) -> (String, String) {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    let scope_date = format!("{year:04}{month:02}{day:02}");
    let amz_date = format!("{scope_date}T{hour:02}{minute:02}{second:02}Z");
    (amz_date, scope_date)
}

/// Howard Hinnant's civil-from-days algorithm (UTC).
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Official AWS SigV4 test suite vector: `get-vanilla`.
    #[test]
    fn matches_aws_sigv4_get_vanilla_test_vector() {
        let creds = Credentials {
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
        };
        let mut headers = BTreeMap::new();
        headers.insert("host".into(), vec!["example.amazonaws.com".into()]);
        headers.insert("x-amz-date".into(), vec!["20150830T123600Z".into()]);

        let auth = build_authorization_header(
            "GET",
            "/",
            "",
            &headers,
            EMPTY_PAYLOAD_SHA256,
            &creds,
            "us-east-1",
            "service",
            "20150830T123600Z",
            "20150830",
        );

        assert_eq!(
            auth,
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
             SignedHeaders=host;x-amz-date, \
             Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
        );
    }

    /// Official AWS S3 SigV4 presigned GET URL example from AWS S3 documentation
    /// (`examplebucket.s3.amazonaws.com/test.txt`, `20130524T000000Z`, 86400s).
    #[test]
    fn matches_aws_s3_presigned_get_vector() {
        let creds = Credentials {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
        };
        // 2013-05-24T00:00:00Z = 1369353600 seconds since UNIX_EPOCH.
        let timestamp = UNIX_EPOCH + Duration::from_secs(1_369_353_600);
        let url = reqwest::Url::parse("https://examplebucket.s3.amazonaws.com/test.txt")
            .expect("valid url");

        let presigned = presign_url_at(
            "GET",
            &url,
            &creds,
            "us-east-1",
            "s3",
            Duration::from_secs(86_400),
            &[],
            timestamp,
        );

        let query = presigned.query().expect("query string");
        assert!(
            query.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"),
            "query: {query}"
        );
        assert!(
            query.contains(
                "X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request"
            ),
            "query: {query}"
        );
        assert!(query.contains("X-Amz-Date=20130524T000000Z"), "query: {query}");
        assert!(query.contains("X-Amz-Expires=86400"), "query: {query}");
        assert!(query.contains("X-Amz-SignedHeaders=host"), "query: {query}");
        assert!(
            query.ends_with(
                "&X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
            ),
            "unexpected presigned URL: {presigned}"
        );
    }

    #[test]
    fn sign_request_sets_required_sigv4_headers_including_port() {
        let creds = Credentials {
            access_key_id: "minioadmin".into(),
            secret_access_key: "minioadmin".into(),
        };
        let url = reqwest::Url::parse("http://127.0.0.1:9000/my-bucket/folder/hello%20world.txt")
            .expect("valid url");
        let mut req = reqwest::Request::new(reqwest::Method::PUT, url);
        let timestamp = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        sign_request_at(&mut req, &creds, "us-east-1", "s3", b"hello", timestamp);

        assert_eq!(req.headers()["host"], "127.0.0.1:9000");
        assert!(req.headers().contains_key("x-amz-date"));
        assert_eq!(
            req.headers()["x-amz-content-sha256"],
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        let auth = req.headers()["authorization"].to_str().expect("auth str");
        assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=minioadmin/"));
        assert!(auth.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"));
    }
}
