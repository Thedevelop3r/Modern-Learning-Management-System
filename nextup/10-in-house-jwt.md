<div align="center">

# 10 · In-house JWT signing

![area](https://img.shields.io/badge/area-crates%2Fauth%2C%20live%2C%20push-6366F1) ![size](https://img.shields.io/badge/size-M-F59E0B) ![win](https://img.shields.io/badge/win-%E2%88%928%20crates-22C55E)

</div>

## Why

`jsonwebtoken` pulls in 8 crates, and with them a second generation of the
hashing crates (sha2 and hmac 0.10/0.12 next to 0.11/0.13). We use it in a
narrow way: fixed algorithms, fixed claims, our own keys. That's a few
dozen lines with crates we already depend on.

> [!CAUTION]
> This is security code. Keep it small and boring, test it against
> known-good tokens, and get two reviewers. Don't add features we don't use:
> no `alg` negotiation, no `none`, no JWK fetching.

## What exists today

| Use | Algorithm | Where |
|---|---|---|
| Tenant access tokens | HS256 | `backend/crates/auth/src/token.rs` |
| Platform staff tokens | HS256 | `backend/crates/auth/src/platform_token.rs` |
| Live room tokens | HS256 | `backend/crates/live/src/room_token.rs` |
| APNs provider token | ES256 (P-256) | `backend/crates/push/src/apns.rs` |
| FCM OAuth assertion | RS256 | `backend/crates/push/src/fcm.rs` |

Already in the build: `hmac`, `sha2`, `base64` and `aws-lc-rs` (through
rustls), which can sign ES256 and RS256.

## Plan

### 1. A tiny `mlms-jwt` crate

Create `backend/crates/jwt/`:

```rust
pub enum Key<'a> { Hs256(&'a [u8]), Es256Pkcs8(&'a [u8]), Rs256Pkcs8(&'a [u8]) }

pub fn encode<C: Serialize>(header_kid: Option<&str>, claims: &C, key: Key) -> Result<String, JwtError>;

/// HS256 only: the only algorithm we ever verify.
pub fn decode_hs256<C: DeserializeOwned>(token: &str, secret: &[u8], v: &Validation) -> Result<C, JwtError>;

pub struct Validation { pub audience: Option<&'static str>, pub leeway_secs: u64 }
```

Rules for `decode_hs256`:

1. Exactly three base64url (no padding) segments; reject anything else.
2. The header must say `{"alg":"HS256"}` (plus `typ` if present). Reject
   every other `alg` **before** looking at the signature.
3. Compare the signature in **constant time** (`hmac::Mac::verify_slice`).
4. Check `exp`, `nbf` (when present) and `aud` (when configured), with leeway.
5. Only then deserialise the claims.

### 2. Swap callers one at a time

Each module has its own tests: the auth token round trips, the room-token
audience check, and the APNs and FCM signature checks against their public
test keys in `crates/push/testdata/`. Swap one module, run its tests, then
move to the next.

### 3. Remove the dependency

Delete `jsonwebtoken` from the workspace and crate `Cargo.toml`s, and check
`cargo tree -d` for the hashing duplicates.

## Tests

- [ ] Unit: tokens made by `jsonwebtoken` (generate fixtures before removing it) decode with the new code, and the other way round
- [ ] Unit: rejects `alg: none`, `alg: HS512`, a changed payload, a wrong secret, expired, not-yet-valid, wrong audience, 2 or 4 segments, and padding
- [ ] Unit: the ES256 and RS256 signatures verify with the public keys in `crates/push/testdata/`
- [ ] Integration: the full suite (login, refresh, platform console and live join all use these tokens)

## Done when

- [ ] `jsonwebtoken` is gone from `Cargo.lock`
- [ ] Two reviewers have approved the crate
- [ ] fmt, clippy and the full test suite pass
