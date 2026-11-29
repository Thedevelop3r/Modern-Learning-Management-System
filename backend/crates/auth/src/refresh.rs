//! Opaque refresh tokens (PLAN.md §8): 256 random bits, handed to the
//! client once and stored only as a SHA-256 hash.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// A new refresh token and its stored form. Not `Debug`, to keep the token
/// out of logs.
pub struct RefreshToken {
    token: String,
    hash: Vec<u8>,
}

impl RefreshToken {
    pub fn generate() -> Self {
        let bytes: [u8; 32] = rand::random();
        let token = URL_SAFE_NO_PAD.encode(bytes);
        let hash = refresh_token_hash(&token);
        Self { token, hash }
    }

    /// The value given to the client.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// The value stored in the database.
    pub fn hash(&self) -> &[u8] {
        &self.hash
    }
}

/// The stored form of a presented token. Tokens carry 256 random bits, so a
/// fast unsalted hash is enough: there is nothing to guess or look up.
pub fn refresh_token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_url_safe_and_hashed() {
        let first = RefreshToken::generate();
        let second = RefreshToken::generate();
        assert_ne!(first.token(), second.token());
        assert_eq!(
            first.token().len(),
            43,
            "32 bytes, base64url without padding"
        );
        assert!(
            first
                .token()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_eq!(first.hash().len(), 32);
        assert_eq!(first.hash(), refresh_token_hash(first.token()).as_slice());
        assert_ne!(first.hash(), second.hash());
    }
}
