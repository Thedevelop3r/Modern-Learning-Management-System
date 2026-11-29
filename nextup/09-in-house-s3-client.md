<div align="center">

# 09 · An in-house S3 client

![area](https://img.shields.io/badge/area-crates%2Fstorage-6366F1) ![size](https://img.shields.io/badge/size-M-F59E0B) ![win](https://img.shields.io/badge/win-%E2%88%9238%20crates-22C55E)

</div>

## Why

`aws-sdk-s3` is the single heaviest dependency in the backend. It removes
**38 crates** from the build when it goes, and it drags in a second, older
HTTP and TLS stack (hyper 0.14, h2 0.3, rustls 0.21) alongside the one axum
and reqwest already use. It's also one of the slowest crates to compile.
We use seven operations from it.

## What exists today

| Piece | Where |
|---|---|
| Every S3 call in the codebase | `backend/crates/storage/src/lib.rs`: `client`, `ensure_bucket`, `presign_upload`, `presign_download`, `object_exists`, `upload_file`, `delete_object` |
| Hand-written AWS SigV4 signing, already in production code | `backend/crates/storage/src/kms.rs` and `backend/crates/mail/src/ses.rs` |
| Bucket default encryption | called by the provisioner through `ensure_tenant_bucket_key` |
| Local S3 | RustFS in Compose and in tests (`rustfs/rustfs`) |

## Plan

### 1. Share the signer

Move the SigV4 code from `kms.rs` and `ses.rs` into one module, for example
`crates/storage/src/sigv4.rs` (or a tiny `mlms-aws-sign` crate, if `mail`
needs it without `storage`). Give it two entry points:

```rust
/// Signs a request in place: adds x-amz-date, x-amz-content-sha256 and Authorization.
pub fn sign_request(req: &mut reqwest::Request, creds: &Credentials, region: &str, service: &str);

/// A presigned URL (query-string auth) valid for `expires`.
pub fn presign_url(method: &str, url: &Url, creds: &Credentials, region: &str, expires: Duration) -> Url;
```

Test it against the **published AWS SigV4 test suite vectors**, not only
round trips.

### 2. Write the client

Create `crates/storage/src/s3.rs` with a `S3Client { http: reqwest::Client, endpoint, region, creds, path_style }`:

| Operation | Request |
|---|---|
| create bucket | `PUT /{bucket}`, plus a `CreateBucketConfiguration` body outside `us-east-1` |
| bucket encryption | `PUT /{bucket}?encryption` with the XML body |
| put object | `PUT /{bucket}/{key}`, streaming the body |
| head object | `HEAD /{bucket}/{key}` (404 means it doesn't exist) |
| delete object | `DELETE /{bucket}/{key}` |
| presign GET and PUT | `presign_url` |

- Use **path-style** URLs when an endpoint is configured (RustFS, MinIO, R2),
  and virtual-hosted style for AWS.
- Parse S3's XML error bodies just enough to report `Code` and `Message`.
  Don't add an XML crate; the shapes are small and fixed.

### 3. Swap it in

Keep the public functions in `lib.rs` with the same signatures, so callers
don't change. Then remove `aws-sdk-s3` and `aws-config` from
`crates/storage/Cargo.toml` and the workspace `Cargo.toml`.

### 4. Measure

```bash
cargo tree -p lms-api --prefix none | sort -u | wc -l   # before and after
cargo build --timings -p lms-api                          # attach the HTML report
```

## Tests

- [ ] Unit: SigV4 against AWS's published vectors; presigned URLs match a known-good URL for fixed inputs
- [ ] Integration: the existing tests that upload and download through RustFS (content, submissions, imports, certificates) all pass unchanged
- [ ] Integration: a presigned PUT, followed by a presigned GET, through RustFS
- [ ] Manual: one run against real AWS S3, to check virtual-hosted URLs (see guide 08)

## Done when

- [ ] `aws-sdk-s3` and `aws-config` are gone from `Cargo.lock`
- [ ] There is only one hyper, h2 and rustls version in `cargo tree -d`
- [ ] The crate count and build-time change are in the PR description
- [ ] fmt, clippy and the full test suite pass
