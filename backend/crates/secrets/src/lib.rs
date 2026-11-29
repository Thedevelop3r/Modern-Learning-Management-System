//! Sealing of secrets stored at rest, such as tenant database passwords in the
//! control database (PLAN.md §8).
//!
//! Sealed values are lowercase hex of `nonce (24 bytes) || ciphertext || tag`,
//! encrypted with XChaCha20-Poly1305 under a 32-byte platform key. The key
//! lives outside the database (environment / secret manager).

use chacha20poly1305::{AeadInOut, Key, KeyInit, XChaCha20Poly1305, XNonce};
use rand::Rng;

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SecretsError {
    #[error("invalid key: expected 64 hex characters")]
    InvalidKey,
    #[error("malformed sealed value")]
    Malformed,
    #[error("sealed value could not be decrypted with this key")]
    Decryption,
}

/// Encrypts and decrypts small secrets. Not `Debug`, to keep the key out of logs.
#[derive(Clone)]
pub struct SecretBox {
    key: [u8; KEY_LEN],
}

impl SecretBox {
    pub fn from_hex(hex_key: &str) -> Result<Self, SecretsError> {
        let bytes = decode_hex(hex_key).ok_or(SecretsError::InvalidKey)?;
        let key = bytes.try_into().map_err(|_| SecretsError::InvalidKey)?;
        Ok(Self { key })
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&Key::from(self.key))
    }

    pub fn seal(&self, plaintext: &[u8]) -> String {
        let nonce_bytes: [u8; NONCE_LEN] = rand::random();
        let mut buffer = plaintext.to_vec();
        self.cipher()
            .encrypt_in_place(&XNonce::from(nonce_bytes), b"", &mut buffer)
            .expect("a Vec buffer always has room for the tag");

        let mut sealed = Vec::with_capacity(NONCE_LEN + buffer.len());
        sealed.extend_from_slice(&nonce_bytes);
        sealed.extend_from_slice(&buffer);
        encode_hex(&sealed)
    }

    pub fn open(&self, sealed: &str) -> Result<Vec<u8>, SecretsError> {
        let bytes = decode_hex(sealed).ok_or(SecretsError::Malformed)?;
        if bytes.len() < NONCE_LEN + TAG_LEN {
            return Err(SecretsError::Malformed);
        }
        let (nonce_bytes, ciphertext) = bytes.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce_bytes
            .try_into()
            .map_err(|_| SecretsError::Malformed)?;

        let mut buffer = ciphertext.to_vec();
        self.cipher()
            .decrypt_in_place(&XNonce::from(nonce), b"", &mut buffer)
            .map_err(|_| SecretsError::Decryption)?;
        Ok(buffer)
    }

    pub fn seal_str(&self, plaintext: &str) -> String {
        self.seal(plaintext.as_bytes())
    }

    pub fn open_str(&self, sealed: &str) -> Result<String, SecretsError> {
        String::from_utf8(self.open(sealed)?).map_err(|_| SecretsError::Malformed)
    }
}

/// Generates a random alphanumeric password (for machine credentials).
pub fn generate_password(len: usize) -> String {
    rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(len)
        .map(char::from)
        .collect()
}

fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16)?;
            let low = char::from(pair[1]).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
    const OTHER_KEY: &str = "ff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    fn secret_box(key: &str) -> SecretBox {
        SecretBox::from_hex(key).expect("valid key")
    }

    #[test]
    fn seals_and_opens() {
        let sb = secret_box(KEY);
        let sealed = sb.seal_str("tenant-db-password");
        assert_ne!(sealed, "tenant-db-password");
        assert_eq!(sb.open_str(&sealed), Ok("tenant-db-password".to_owned()));
    }

    #[test]
    fn uses_a_fresh_nonce_each_time() {
        let sb = secret_box(KEY);
        assert_ne!(sb.seal_str("same"), sb.seal_str("same"));
    }

    #[test]
    fn detects_tampering() {
        let sb = secret_box(KEY);
        let mut sealed = sb.seal_str("secret").into_bytes();
        let last = sealed.len() - 1;
        sealed[last] = if sealed[last] == b'0' { b'1' } else { b'0' };
        let tampered = String::from_utf8(sealed).expect("hex is utf-8");
        assert_eq!(sb.open_str(&tampered), Err(SecretsError::Decryption));
    }

    #[test]
    fn rejects_the_wrong_key() {
        let sealed = secret_box(KEY).seal_str("secret");
        assert_eq!(
            secret_box(OTHER_KEY).open_str(&sealed),
            Err(SecretsError::Decryption)
        );
    }

    #[test]
    fn rejects_malformed_input() {
        let sb = secret_box(KEY);
        assert_eq!(sb.open("zz"), Err(SecretsError::Malformed));
        assert_eq!(sb.open("abc"), Err(SecretsError::Malformed));
        assert_eq!(sb.open("00"), Err(SecretsError::Malformed));
        assert!(SecretBox::from_hex("00").is_err());
        assert!(SecretBox::from_hex(&"g".repeat(64)).is_err());
    }

    #[test]
    fn generates_alphanumeric_passwords() {
        let password = generate_password(40);
        assert_eq!(password.len(), 40);
        assert!(password.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(password, generate_password(40));
    }
}
