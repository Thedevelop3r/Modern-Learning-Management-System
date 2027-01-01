//! Fixed-algorithm JWT signing and verification.
//!
//! Supports only the exact algorithms this workspace uses:
//! - HS256 (sign and verify) for tenant, platform, and live-room tokens
//! - ES256 (P-256) for APNs provider tokens
//! - RS256 (PKCS#1 v1.5) for FCM OAuth2 assertions
//!
//! No algorithm negotiation, no `alg: none`, no JWK fetching.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{self, EcdsaKeyPair, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

#[derive(Debug, thiserror::Error)]
pub enum JwtError {
    #[error("jwt encoding failed: {0}")]
    Encode(String),
    #[error("invalid or expired jwt")]
    Invalid,
}

/// Signing key for [`encode`].
pub enum SigningKey<'a> {
    Hs256(&'a [u8]),
    Es256Pem(&'a [u8]),
    Rs256Pem(&'a [u8]),
}

/// Validation parameters for [`decode_hs256`].
#[derive(Debug, Clone, Default)]
pub struct Validation {
    pub audience: Option<&'static str>,
    pub leeway_secs: u64,
    pub require_exp: bool,
    pub require_sub: bool,
}

#[derive(Serialize)]
struct Header<'a> {
    alg: &'a str,
    typ: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    kid: Option<&'a str>,
}

#[derive(Deserialize)]
struct RawHeader {
    alg: String,
}

#[derive(Deserialize)]
struct StandardClaims {
    exp: Option<u64>,
    nbf: Option<u64>,
    sub: Option<serde_json::Value>,
    aud: Option<Audience>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    Single(String),
    Multiple(Vec<String>),
}

impl Audience {
    fn contains(&self, expected: &str) -> bool {
        match self {
            Self::Single(s) => s == expected,
            Self::Multiple(list) => list.iter().any(|s| s == expected),
        }
    }
}

/// Strips PEM armour and base64-decodes the inner DER bytes.
pub fn decode_pem(pem: &[u8]) -> Result<Vec<u8>, JwtError> {
    let text = std::str::from_utf8(pem).map_err(|e| JwtError::Encode(e.to_string()))?;
    let mut b64 = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("-----") {
            continue;
        }
        b64.push_str(trimmed);
    }
    if b64.is_empty() {
        return Err(JwtError::Encode("empty PEM block".into()));
    }
    STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| JwtError::Encode(format!("invalid PEM base64: {e}")))
}

/// Validates that `pem` parses as a P-256 PKCS#8 private key.
pub fn validate_es256_pem(pem: &[u8]) -> Result<Vec<u8>, JwtError> {
    let der = decode_pem(pem)?;
    EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &der)
        .map_err(|e| JwtError::Encode(format!("invalid EC private key: {e}")))?;
    Ok(der)
}

/// Validates that `pem` parses as an RSA PKCS#8 or PKCS#1 private key.
pub fn validate_rs256_pem(pem: &[u8]) -> Result<Vec<u8>, JwtError> {
    let der = decode_pem(pem)?;
    RsaKeyPair::from_pkcs8(&der)
        .or_else(|_| RsaKeyPair::from_der(&der))
        .map_err(|e| JwtError::Encode(format!("invalid RSA private key: {e}")))?;
    Ok(der)
}

/// Signs `claims` into a compact JWS (`header.payload.signature`).
pub fn encode<C: Serialize>(
    kid: Option<&str>,
    claims: &C,
    key: SigningKey<'_>,
) -> Result<String, JwtError> {
    let alg = match key {
        SigningKey::Hs256(_) => "HS256",
        SigningKey::Es256Pem(_) => "ES256",
        SigningKey::Rs256Pem(_) => "RS256",
    };
    let header_json = serde_json::to_vec(&Header {
        alg,
        typ: "JWT",
        kid,
    })
    .map_err(|e| JwtError::Encode(e.to_string()))?;
    let payload_json = serde_json::to_vec(claims).map_err(|e| JwtError::Encode(e.to_string()))?;

    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(&header_json),
        URL_SAFE_NO_PAD.encode(&payload_json)
    );

    let sig_bytes: Vec<u8> = match key {
        SigningKey::Hs256(secret) => {
            let mut mac = Hmac::<Sha256>::new_from_slice(secret)
                .map_err(|e| JwtError::Encode(e.to_string()))?;
            mac.update(signing_input.as_bytes());
            mac.finalize().into_bytes().to_vec()
        }
        SigningKey::Es256Pem(pem) => {
            let der = decode_pem(pem)?;
            let kp = EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &der)
                .map_err(|e| JwtError::Encode(format!("invalid EC key: {e}")))?;
            let rng = SystemRandom::new();
            kp.sign(&rng, signing_input.as_bytes())
                .map_err(|e| JwtError::Encode(format!("ES256 sign failed: {e}")))?
                .as_ref()
                .to_vec()
        }
        SigningKey::Rs256Pem(pem) => {
            let der = decode_pem(pem)?;
            let kp = RsaKeyPair::from_pkcs8(&der)
                .or_else(|_| RsaKeyPair::from_der(&der))
                .map_err(|e| JwtError::Encode(format!("invalid RSA key: {e}")))?;
            let rng = SystemRandom::new();
            let mut sig = vec![0u8; kp.public_modulus_len()];
            kp.sign(
                &signature::RSA_PKCS1_SHA256,
                &rng,
                signing_input.as_bytes(),
                &mut sig,
            )
            .map_err(|e| JwtError::Encode(format!("RS256 sign failed: {e}")))?;
            sig
        }
    };

    Ok(format!(
        "{signing_input}.{}",
        URL_SAFE_NO_PAD.encode(&sig_bytes)
    ))
}

/// Verifies an HS256 token in constant time and decodes its claims.
pub fn decode_hs256<C: DeserializeOwned>(
    token: &str,
    secret: &[u8],
    validation: &Validation,
) -> Result<C, JwtError> {
    let mut parts = token.split('.');
    let Some(header_b64) = parts.next() else {
        return Err(JwtError::Invalid);
    };
    let Some(payload_b64) = parts.next() else {
        return Err(JwtError::Invalid);
    };
    let Some(sig_b64) = parts.next() else {
        return Err(JwtError::Invalid);
    };
    if parts.next().is_some() {
        return Err(JwtError::Invalid);
    }
    if header_b64.contains('=') || payload_b64.contains('=') || sig_b64.contains('=') {
        return Err(JwtError::Invalid);
    }

    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64.as_bytes())
        .map_err(|_| JwtError::Invalid)?;
    let header: RawHeader =
        serde_json::from_slice(&header_bytes).map_err(|_| JwtError::Invalid)?;
    if header.alg != "HS256" {
        return Err(JwtError::Invalid);
    }

    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sig_b64.as_bytes())
        .map_err(|_| JwtError::Invalid)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).map_err(|_| JwtError::Invalid)?;
    mac.update(header_b64.as_bytes());
    mac.update(b".");
    mac.update(payload_b64.as_bytes());
    mac.verify_slice(&sig_bytes).map_err(|_| JwtError::Invalid)?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64.as_bytes())
        .map_err(|_| JwtError::Invalid)?;
    let std_claims: StandardClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| JwtError::Invalid)?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if validation.require_exp && std_claims.exp.is_none() {
        return Err(JwtError::Invalid);
    }
    if let Some(exp) = std_claims.exp
        && now > exp.saturating_add(validation.leeway_secs)
    {
        return Err(JwtError::Invalid);
    }
    if let Some(nbf) = std_claims.nbf
        && now.saturating_add(validation.leeway_secs) < nbf
    {
        return Err(JwtError::Invalid);
    }
    if validation.require_sub && std_claims.sub.is_none() {
        return Err(JwtError::Invalid);
    }
    if let Some(expected_aud) = validation.audience {
        let Some(aud) = &std_claims.aud else {
            return Err(JwtError::Invalid);
        };
        if !aud.contains(expected_aud) {
            return Err(JwtError::Invalid);
        }
    }

    serde_json::from_slice(&payload_bytes).map_err(|_| JwtError::Invalid)
}

/// Extracts the inner BIT STRING payload from an ASN.1 DER SubjectPublicKeyInfo
/// structure (removing the leading unused-bits byte).
fn extract_spki_bit_string(spki: &[u8]) -> Result<&[u8], JwtError> {
    fn read_tlv(input: &[u8]) -> Result<(u8, &[u8], &[u8]), JwtError> {
        let (&tag, rest) = input.split_first().ok_or(JwtError::Invalid)?;
        let (&first_len, rest) = rest.split_first().ok_or(JwtError::Invalid)?;
        let (len, rest) = if first_len & 0x80 == 0 {
            (usize::from(first_len), rest)
        } else {
            let count = usize::from(first_len & 0x7F);
            if count == 0 || count > 4 || rest.len() < count {
                return Err(JwtError::Invalid);
            }
            let mut len = 0usize;
            for &b in &rest[..count] {
                len = (len << 8) | usize::from(b);
            }
            (len, &rest[count..])
        };
        if rest.len() < len {
            return Err(JwtError::Invalid);
        }
        Ok((tag, &rest[..len], &rest[len..]))
    }

    let (seq_tag, seq_body, _) = read_tlv(spki)?;
    if seq_tag != 0x30 {
        return Err(JwtError::Invalid);
    }
    let (alg_tag, _, rest) = read_tlv(seq_body)?;
    if alg_tag != 0x30 {
        return Err(JwtError::Invalid);
    }
    let (bit_tag, bit_body, _) = read_tlv(rest)?;
    if bit_tag != 0x03 || bit_body.len() < 2 || bit_body[0] != 0 {
        return Err(JwtError::Invalid);
    }
    Ok(&bit_body[1..])
}

/// Verifies an ES256 JWT against a P-256 SPKI public key PEM and decodes its claims.
pub fn decode_es256_spki_pem<C: DeserializeOwned>(
    token: &str,
    public_key_pem: &[u8],
) -> Result<C, JwtError> {
    decode_asymmetric(
        token,
        "ES256",
        public_key_pem,
        &signature::ECDSA_P256_SHA256_FIXED,
    )
}

/// Verifies an RS256 JWT against an RSA SPKI public key PEM and decodes its claims.
pub fn decode_rs256_spki_pem<C: DeserializeOwned>(
    token: &str,
    public_key_pem: &[u8],
) -> Result<C, JwtError> {
    decode_asymmetric(
        token,
        "RS256",
        public_key_pem,
        &signature::RSA_PKCS1_2048_8192_SHA256,
    )
}

fn decode_asymmetric<C: DeserializeOwned>(
    token: &str,
    expected_alg: &str,
    public_key_pem: &[u8],
    alg: &'static dyn signature::VerificationAlgorithm,
) -> Result<C, JwtError> {
    let mut parts = token.split('.');
    let (Some(header_b64), Some(payload_b64), Some(sig_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(JwtError::Invalid);
    };
    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64.as_bytes())
        .map_err(|_| JwtError::Invalid)?;
    let header: RawHeader =
        serde_json::from_slice(&header_bytes).map_err(|_| JwtError::Invalid)?;
    if header.alg != expected_alg {
        return Err(JwtError::Invalid);
    }
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sig_b64.as_bytes())
        .map_err(|_| JwtError::Invalid)?;
    let spki = decode_pem(public_key_pem).map_err(|_| JwtError::Invalid)?;
    let raw_key = extract_spki_bit_string(&spki)?;
    let signing_input = format!("{header_b64}.{payload_b64}");
    signature::UnparsedPublicKey::new(alg, raw_key)
        .verify(signing_input.as_bytes(), &sig_bytes)
        .map_err(|_| JwtError::Invalid)?;
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64.as_bytes())
        .map_err(|_| JwtError::Invalid)?;
    serde_json::from_slice(&payload_bytes).map_err(|_| JwtError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct TestClaims {
        sub: String,
        aud: String,
        exp: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        nbf: Option<u64>,
    }

    fn now_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    #[test]
    fn round_trips_hs256_and_rejects_tampering_and_bad_algorithms() {
        let secret = b"super-secret-key-at-least-32-bytes";
        let claims = TestClaims {
            sub: "user-1".into(),
            aud: "mlms-live".into(),
            exp: now_secs() + 300,
            nbf: None,
        };
        let token = encode(None, &claims, SigningKey::Hs256(secret)).expect("encode");
        let validation = Validation {
            audience: Some("mlms-live"),
            leeway_secs: 10,
            require_exp: true,
            require_sub: true,
        };
        let decoded: TestClaims = decode_hs256(&token, secret, &validation).expect("decode");
        assert_eq!(decoded, claims);

        // Wrong secret
        assert!(decode_hs256::<TestClaims>(&token, b"wrong-secret", &validation).is_err());

        // Wrong audience
        let bad_aud = Validation {
            audience: Some("other"),
            ..validation.clone()
        };
        assert!(decode_hs256::<TestClaims>(&token, secret, &bad_aud).is_err());

        // alg: none attack
        let none_header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#);
        let parts: Vec<&str> = token.split('.').collect();
        let forged = format!("{none_header}.{}.", parts[1]);
        assert!(decode_hs256::<TestClaims>(&forged, secret, &validation).is_err());

        // Expired token
        let expired = TestClaims {
            exp: now_secs().saturating_sub(120),
            ..claims
        };
        let expired_tok = encode(None, &expired, SigningKey::Hs256(secret)).expect("encode");
        assert!(decode_hs256::<TestClaims>(&expired_tok, secret, &validation).is_err());
    }
}
