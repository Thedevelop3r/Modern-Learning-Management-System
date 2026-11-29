//! S3-compatible object storage (AWS S3, Cloudflare R2, MinIO) — PLAN.md §5.

use std::time::Duration;

use anyhow::anyhow;
use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
use aws_sdk_s3::error::DisplayErrorContext;
use aws_sdk_s3::presigning::PresigningConfig;
use mlms_config::ObjectStorageSettings;
use mlms_core::TenantId;

pub use aws_sdk_s3::Client as S3Client;

mod kms;
pub use kms::{KmsClient, KmsError, ensure_tenant_bucket_key};

/// A tenant's own KMS key alias: `alias/{prefix}-{tenant uuid}`,
/// the same `{prefix}-{32 hex chars}` shape [`tenant_bucket_name`] uses for
/// the bucket itself, so the two stay visibly paired in AWS's own console.
pub fn tenant_kms_alias(prefix: &str, tenant_id: TenantId) -> String {
    format!("{prefix}-kms-{}", tenant_id.as_uuid().simple())
}

pub fn client(settings: &ObjectStorageSettings) -> S3Client {
    let credentials = Credentials::new(
        &settings.access_key_id,
        &settings.secret_access_key,
        None,
        None,
        "mlms-config",
    );
    let mut builder = aws_sdk_s3::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new(settings.region.clone()))
        .credentials_provider(credentials)
        // Path-style addressing works with MinIO and R2 as well as S3.
        .force_path_style(true);
    if let Some(endpoint) = &settings.endpoint {
        builder = builder.endpoint_url(endpoint);
    }
    S3Client::from_conf(builder.build())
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
    match client.head_bucket().bucket(bucket).send().await {
        Ok(_) => return Ok(()),
        Err(err) => {
            let not_found = err.raw_response().map(|r| r.status().as_u16()) == Some(404)
                || err.as_service_error().is_some_and(|e| e.is_not_found());
            if !not_found {
                return Err(anyhow!(
                    "checking bucket {bucket}: {}",
                    DisplayErrorContext(&err)
                ));
            }
        }
    }

    match client.create_bucket().bucket(bucket).send().await {
        Ok(_) => Ok(()),
        Err(err)
            if err
                .as_service_error()
                .is_some_and(|e| e.is_bucket_already_owned_by_you()) =>
        {
            Ok(())
        }
        Err(err) => Err(anyhow!(
            "creating bucket {bucket}: {}",
            DisplayErrorContext(&err)
        )),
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
    let request = client
        .put_object()
        .bucket(bucket)
        .key(key)
        .content_type(content_type)
        .presigned(PresigningConfig::expires_in(expires_in)?)
        .await
        .map_err(|err| {
            anyhow!(
                "presigning upload for {bucket}/{key}: {}",
                DisplayErrorContext(&err)
            )
        })?;
    Ok(request.uri().to_owned())
}

/// A short-lived URL the client can `GET` the object's bytes from directly
/// (PLAN.md §5 step 4).
pub async fn presign_download(
    client: &S3Client,
    bucket: &str,
    key: &str,
    expires_in: Duration,
) -> anyhow::Result<String> {
    let request = client
        .get_object()
        .bucket(bucket)
        .key(key)
        .presigned(PresigningConfig::expires_in(expires_in)?)
        .await
        .map_err(|err| {
            anyhow!(
                "presigning download for {bucket}/{key}: {}",
                DisplayErrorContext(&err)
            )
        })?;
    Ok(request.uri().to_owned())
}

/// Whether an object exists yet -- used by `bins/workers`' video-transcode
/// job to tell "the client hasn't finished its presigned upload
/// yet" (retry later) apart from a real failure, since nothing here ever
/// gets a confirm callback for a direct-to-bucket upload.
pub async fn object_exists(client: &S3Client, bucket: &str, key: &str) -> anyhow::Result<bool> {
    match client.head_object().bucket(bucket).key(key).send().await {
        Ok(_) => Ok(true),
        Err(err) => {
            let not_found = err.raw_response().map(|r| r.status().as_u16()) == Some(404)
                || err.as_service_error().is_some_and(|e| e.is_not_found());
            if not_found {
                Ok(false)
            } else {
                Err(anyhow!(
                    "checking {bucket}/{key}: {}",
                    DisplayErrorContext(&err)
                ))
            }
        }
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
    let body = aws_sdk_s3::primitives::ByteStream::from_path(path)
        .await
        .map_err(|err| anyhow!("reading {}: {err}", path.display()))?;
    client
        .put_object()
        .bucket(bucket)
        .key(key)
        .content_type(content_type)
        .body(body)
        .send()
        .await
        .map_err(|err| anyhow!("uploading {bucket}/{key}: {}", DisplayErrorContext(&err)))?;
    Ok(())
}

/// Best-effort delete; a missing object is not an error.
pub async fn delete_object(client: &S3Client, bucket: &str, key: &str) -> anyhow::Result<()> {
    client
        .delete_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .map_err(|err| anyhow!("deleting {bucket}/{key}: {}", DisplayErrorContext(&err)))?;
    Ok(())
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
