//! S3-compatible object storage (AWS S3, Cloudflare R2, MinIO) — PLAN.md §5.

use std::time::Duration;

use anyhow::anyhow;
use mlms_config::ObjectStorageSettings;
use mlms_core::TenantId;

mod kms;
mod s3;
pub mod sigv4;

pub use kms::{KmsClient, KmsError, ensure_tenant_bucket_key};
pub use s3::{S3Client, S3Error};

/// A tenant's own KMS key alias: `alias/{prefix}-{tenant uuid}`,
/// the same `{prefix}-{32 hex chars}` shape [`tenant_bucket_name`] uses for
/// the bucket itself, so the two stay visibly paired in AWS's own console.
pub fn tenant_kms_alias(prefix: &str, tenant_id: TenantId) -> String {
    format!("{prefix}-kms-{}", tenant_id.as_uuid().simple())
}

pub fn client(settings: &ObjectStorageSettings) -> S3Client {
    S3Client::new(
        settings.endpoint.clone(),
        settings.region.clone(),
        settings.access_key_id.clone(),
        settings.secret_access_key.clone(),
    )
}

/// Bucket names use the tenant id, not the slug, because slugs can change
/// (PLAN.md §5). `{prefix}-{32 hex chars}` stays within the 63-char limit.
pub fn tenant_bucket_name(prefix: &str, tenant_id: TenantId) -> String {
    format!("{prefix}-{}", tenant_id.as_uuid().simple())
}

/// Creates the bucket if it does not exist. Safe to call repeatedly.
///
/// New buckets are private by default on S3, R2 and MinIO. Per-tenant
/// encryption keys are applied separately, by [`ensure_tenant_bucket_key`]
/// -- not here, since that step needs the tenant's own KMS alias
/// name, not just the bucket name this function takes. Lifecycle rules are
/// still a later step.
pub async fn ensure_bucket(client: &S3Client, bucket: &str) -> anyhow::Result<()> {
    match client.head_bucket_req(bucket).await {
        Ok(()) => return Ok(()),
        Err(err) if err.is_not_found() => {}
        Err(err) => return Err(anyhow!("checking bucket {bucket}: {err}")),
    }

    match client.create_bucket_req(bucket).await {
        Ok(()) => Ok(()),
        Err(err) if err.is_bucket_already_owned_by_you() => Ok(()),
        Err(err) => Err(anyhow!("creating bucket {bucket}: {err}")),
    }
}

/// A short-lived URL the client can `PUT` the object's bytes to directly, no
/// bytes through the API (PLAN.md §5 step 1–2).
pub async fn presign_upload(
    client: &S3Client,
    bucket: &str,
    key: &str,
    content_type: &str,
    expires_in: Duration,
) -> anyhow::Result<String> {
    client
        .presign_put(bucket, key, content_type, expires_in)
        .map_err(|err| anyhow!("presigning upload for {bucket}/{key}: {err}"))
}

/// A short-lived URL the client can `GET` the object's bytes from directly
/// (PLAN.md §5 step 4).
pub async fn presign_download(
    client: &S3Client,
    bucket: &str,
    key: &str,
    expires_in: Duration,
) -> anyhow::Result<String> {
    client
        .presign_get(bucket, key, expires_in)
        .map_err(|err| anyhow!("presigning download for {bucket}/{key}: {err}"))
}

/// Whether an object exists yet -- used by `bins/workers`' video-transcode
/// job to tell "the client hasn't finished its presigned upload
/// yet" (retry later) apart from a real failure, since nothing here ever
/// gets a confirm callback for a direct-to-bucket upload.
pub async fn object_exists(client: &S3Client, bucket: &str, key: &str) -> anyhow::Result<bool> {
    match client.head_object_req(bucket, key).await {
        Ok(()) => Ok(true),
        Err(err) if err.is_not_found() => Ok(false),
        Err(err) => Err(anyhow!("checking {bucket}/{key}: {err}")),
    }
}

/// Uploads a local file's bytes directly (not a presigned URL) -- used by
/// `bins/workers`' video-transcode job to push ffmpeg's own HLS
/// output (a manifest plus its segment files) back to the tenant's bucket.
pub async fn upload_file(
    client: &S3Client,
    bucket: &str,
    key: &str,
    path: &std::path::Path,
    content_type: &str,
) -> anyhow::Result<()> {
    let body =
        std::fs::read(path).map_err(|err| anyhow!("reading {}: {err}", path.display()))?;
    client
        .put_object_bytes(bucket, key, Some(content_type), body)
        .await
        .map_err(|err| anyhow!("uploading {bucket}/{key}: {err}"))?;
    Ok(())
}

/// Best-effort delete; a missing object is not an error.
pub async fn delete_object(client: &S3Client, bucket: &str, key: &str) -> anyhow::Result<()> {
    match client.delete_object_req(bucket, key).await {
        Ok(()) => Ok(()),
        Err(err) if err.is_not_found() => Ok(()),
        Err(err) => Err(anyhow!("deleting {bucket}/{key}: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_names_are_valid_s3_names() {
        let name = tenant_bucket_name("mlms-production", TenantId::new());
        assert!(name.len() <= 63);
        assert!(
            name.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
        assert!(name.starts_with("mlms-production-"));
    }

    #[test]
    fn kms_aliases_are_paired_with_their_tenant_s_bucket_name() {
        let tenant_id = TenantId::new();
        let alias = tenant_kms_alias("mlms-production", tenant_id);
        let bucket = tenant_bucket_name("mlms-production", tenant_id);
        // Same tenant uuid in both, so they're visibly paired, but never
        // the exact same string -- the alias always has its own `-kms-`
        // infix distinguishing it from the bucket name.
        assert_ne!(alias, bucket);
        assert!(alias.ends_with(&bucket["mlms-production-".len()..]));
        assert!(alias.starts_with("mlms-production-kms-"));
    }
}
