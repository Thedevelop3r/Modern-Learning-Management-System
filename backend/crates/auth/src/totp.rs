//! Two-factor authentication with authenticator apps (PLAN.md §8):
//! time-based one-time passwords (RFC 6238; HMAC-SHA1, 30-second steps,
//! 6 digits) and single-use recovery codes.

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;

pub const STEP_SECS: u64 = 30;
const DIGITS: usize = 6;
const SECRET_BYTES: usize = 20;
/// Steps either side of now that are accepted, for clock drift.
const DRIFT_STEPS: i64 = 1;
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
/// Recovery code characters, without look-alikes (0/o, 1/l/i).
const RECOVERY_ALPHABET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
pub const RECOVERY_CODES: usize = 10;

/// A TOTP shared secret. Not `Debug`: it is a credential.
pub struct TotpSecret(Vec<u8>);

impl TotpSecret {
    pub fn generate() -> Self {
        let bytes: [u8; SECRET_BYTES] = rand::random();
        Self(bytes.to_vec())
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// Parses the base32 form people type into authenticator apps
    /// (case-insensitive; spaces and padding ignored).
    pub fn from_base32(text: &str) -> Option<Self> {
        base32_decode(text)
            .filter(|bytes| !bytes.is_empty())
            .map(Self)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The secret for manual entry.
    pub fn base32(&self) -> String {
        base32_encode(&self.0)
    }

    /// `otpauth://` URI for QR codes (Key Uri Format).
    pub fn otpauth_uri(&self, issuer: &str, account: &str) -> String {
        let issuer = encode_component(issuer);
        format!(
            "otpauth://totp/{issuer}:{account}?secret={secret}&issuer={issuer}\
             &algorithm=SHA1&digits={DIGITS}&period={STEP_SECS}",
            account = encode_component(account),
            secret = self.base32(),
        )
    }

    /// The code shown at `unix_secs`.
    pub fn code_at(&self, unix_secs: u64) -> String {
        let step = unix_secs / STEP_SECS;
        format!("{:0width$}", hotp(&self.0, step), width = DIGITS)
    }

    /// The step `code` belongs to, if it is valid around `unix_secs` and newer
    /// than `last_used_step` (a code works once).
    pub fn verify(&self, code: &str, unix_secs: u64, last_used_step: Option<i64>) -> Option<i64> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if code.len() != DIGITS || !code.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let now = i64::try_from(unix_secs / STEP_SECS).ok()?;
        (now - DRIFT_STEPS..=now + DRIFT_STEPS)
            .filter(|step| *step >= 0 && last_used_step.is_none_or(|last| *step > last))
            .find(|step| {
                let expected = format!("{:0width$}", hotp(&self.0, *step as u64), width = DIGITS);
                constant_time_eq(expected.as_bytes(), code.as_bytes())
            })
    }
}

/// RFC 4226 HOTP value (before zero-padding).
fn hotp(key: &[u8], counter: u64) -> u32 {
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(key)
        .unwrap_or_else(|_| unreachable!("HMAC accepts keys of any length"));
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let binary = u32::from_be_bytes([
        digest[offset] & 0x7f,
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]);
    binary % 10_u32.pow(DIGITS as u32)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// New single-use recovery codes, formatted `xxxxx-xxxxx`.
pub fn generate_recovery_codes() -> Vec<String> {
    (0..RECOVERY_CODES)
        .map(|_| {
            let chars: Vec<char> = (0..10)
                .map(|_| {
                    let index = rand::random_range(0..RECOVERY_ALPHABET.len());
                    char::from(RECOVERY_ALPHABET[index])
                })
                .collect();
            format!(
                "{}-{}",
                chars[..5].iter().collect::<String>(),
                chars[5..].iter().collect::<String>()
            )
        })
        .collect()
}

/// The form a recovery code is stored and compared in: lower case, without
/// spaces or dashes.
pub fn normalise_recovery_code(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0_u32, 0_u32);
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(BASE32[((buffer >> bits) & 31) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(BASE32[((buffer << (5 - bits)) & 31) as usize]));
    }
    out
}

fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0_u32, 0_u32);
    for c in text.chars().filter(|c| !c.is_whitespace() && *c != '=') {
        let upper = c.to_ascii_uppercase() as u8;
        let value = BASE32.iter().position(|b| *b == upper)?;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Percent-encodes everything but RFC 3986 unreserved characters.
fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The RFC 6238 appendix B SHA-1 secret.
    fn rfc_secret() -> TotpSecret {
        TotpSecret::from_bytes(b"12345678901234567890".to_vec())
    }

    #[test]
    fn matches_rfc_6238_test_vectors() {
        // The RFC lists 8 digits; authenticator apps show the last 6.
        let secret = rfc_secret();
        assert_eq!(secret.code_at(59), "287082");
        assert_eq!(secret.code_at(1_111_111_109), "081804");
        assert_eq!(secret.code_at(1_234_567_890), "005924");
        assert_eq!(secret.code_at(20_000_000_000), "353130");
    }

    #[test]
    fn accepts_neighbouring_steps_once() {
        let secret = rfc_secret();
        let now = 1_111_111_109;
        let code = secret.code_at(now);
        let step = secret.verify(&code, now, None).expect("valid");
        assert_eq!(step, (now / STEP_SECS) as i64);
        assert_eq!(secret.verify(&code, now + STEP_SECS, None), Some(step));
        assert_eq!(secret.verify(&code, now + 2 * STEP_SECS, None), None);
        assert_eq!(secret.verify(&code, now, Some(step)), None, "replayed");
        let next = secret.code_at(now + STEP_SECS);
        assert_eq!(secret.verify(&next, now, Some(step)), Some(step + 1));
        assert_eq!(secret.verify("12345", now, None), None);
        assert_eq!(secret.verify("abcdef", now, None), None);
        assert_eq!(
            secret.verify(&format!("{} {}", &code[..3], &code[3..]), now, None),
            Some(step)
        );
    }

    #[test]
    fn base32_round_trips() {
        assert_eq!(base32_encode(b"foobar"), "MZXW6YTBOI");
        assert_eq!(
            base32_decode("mzxw 6ytb oi==").as_deref(),
            Some(&b"foobar"[..])
        );
        assert_eq!(base32_decode("not base32!"), None);
        let secret = TotpSecret::generate();
        assert_eq!(secret.as_bytes().len(), SECRET_BYTES);
        let parsed = TotpSecret::from_base32(&secret.base32()).expect("parse");
        assert_eq!(parsed.as_bytes(), secret.as_bytes());
    }

    #[test]
    fn builds_otpauth_uris() {
        let uri = rfc_secret().otpauth_uri("High Physics School", "sara@hps.edu.pk");
        assert_eq!(
            uri,
            "otpauth://totp/High%20Physics%20School:sara%40hps.edu.pk\
             ?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=High%20Physics%20School\
             &algorithm=SHA1&digits=6&period=30"
        );
    }

    #[test]
    fn recovery_codes_are_distinct_and_normalised() {
        let codes = generate_recovery_codes();
        assert_eq!(codes.len(), RECOVERY_CODES);
        let unique: std::collections::HashSet<_> = codes.iter().collect();
        assert_eq!(unique.len(), RECOVERY_CODES);
        assert!(
            codes
                .iter()
                .all(|c| c.len() == 11 && c.as_bytes()[5] == b'-')
        );
        assert_eq!(normalise_recovery_code(" AB2CD-EF3GH "), "ab2cdef3gh");
    }
}
