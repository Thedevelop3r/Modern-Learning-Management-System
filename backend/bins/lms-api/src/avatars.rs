//! User profile photos stored in tenant object storage (`crates/storage`).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use mlms_http_common::{ApiError, ProblemDetails};
use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::storage::{bucket_name, bucket_name_for_tenant};
use crate::tenant::Tenant;

/// Maximum accepted profile photo size (2 MiB).
pub const MAX_AVATAR_BYTES: usize = 2 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(upload_my_avatar, delete_my_avatar))
        .routes(routes!(get_user_avatar))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AvatarResponse {
    pub avatar_url: String,
}

/// Sniffs supported raster image formats (JPEG, PNG, WebP) from magic bytes.
pub(crate) fn detect_image_format(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return Some(("image/png", "png"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    None
}

/// Uploads or replaces the signed-in user's profile photo (JPEG, PNG, or WebP, max 2 MiB).
#[utoipa::path(
    put,
    path = "/v1/me/avatar",
    tag = "auth",
    security(("bearer" = [])),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "Uploaded profile photo", body = AvatarResponse),
        (status = 413, description = "Photo exceeds 2 MiB limit", body = ProblemDetails),
        (status = 422, description = "Unsupported or empty image payload", body = ProblemDetails)
    )
)]
async fn upload_my_avatar(
    State(state): State<AppState>,
    access: Access,
    body: Bytes,
) -> Result<Json<AvatarResponse>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::Unprocessable("Avatar image cannot be empty".into()));
    }
    if body.len() > MAX_AVATAR_BYTES {
        return Err(ApiError::Unprocessable(format!(
            "Avatar image must be at most {} bytes",
            MAX_AVATAR_BYTES
        )));
    }
    let Some((content_type, ext)) = detect_image_format(&body) else {
        return Err(ApiError::Unprocessable(
            "Avatar must be a valid JPEG, PNG, or WebP image".into(),
        ));
    };

    let bucket = bucket_name(&state, &access);
    mlms_storage::ensure_bucket(&state.storage, &bucket)
        .await
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("{err}")))?;

    let key = format!("avatars/{}.{ext}", access.user_id());
    state
        .storage
        .put_object()
        .bucket(&bucket)
        .key(&key)
        .content_type(content_type)
        .body(body.into())
        .send()
        .await
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("uploading avatar: {err}")))?;

    let mut tx = access.db().begin().await?;
    sqlx::query(
        "UPDATE users SET avatar_key = $2, avatar_content_type = $3, updated_at = now() \
         WHERE id = $1",
    )
    .bind(access.user_id())
    .bind(&key)
    .bind(content_type)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "user.avatar_updated",
        "user",
        &access.user_id().to_string(),
        json!({ "content_type": content_type }),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(AvatarResponse {
        avatar_url: format!("/v1/users/{}/avatar", access.user_id()),
    }))
}

/// Removes the signed-in user's profile photo.
#[utoipa::path(
    delete,
    path = "/v1/me/avatar",
    tag = "auth",
    security(("bearer" = [])),
    responses(
        (status = 204, description = "Profile photo removed")
    )
)]
async fn delete_my_avatar(
    State(state): State<AppState>,
    access: Access,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let previous_key: Option<String> = sqlx::query_scalar(
        "SELECT avatar_key FROM users WHERE id = $1",
    )
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?
    .flatten();

    sqlx::query(
        "UPDATE users SET avatar_key = NULL, avatar_content_type = NULL, updated_at = now() \
         WHERE id = $1",
    )
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "user.avatar_deleted",
        "user",
        &access.user_id().to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;

    if let Some(key) = previous_key {
        let bucket = bucket_name(&state, &access);
        let _ = state
            .storage
            .delete_object()
            .bucket(&bucket)
            .key(&key)
            .send()
            .await;
    }

    Ok(StatusCode::NO_CONTENT)
}

/// Serves a tenant user's profile photo bytes (or 404 if none is set).
#[utoipa::path(
    get,
    path = "/v1/users/{id}/avatar",
    tag = "auth",
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 200, description = "Profile photo bytes", content_type = "image/jpeg"),
        (status = 404, description = "User has no profile photo", body = ProblemDetails)
    )
)]
async fn get_user_avatar(
    State(state): State<AppState>,
    tenant: Tenant,
    Path(user_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT avatar_key, avatar_content_type FROM users WHERE id = $1 AND status = 'active'",
    )
    .bind(user_id)
    .fetch_optional(&tenant.db)
    .await?;

    let Some((Some(key), content_type)) = row else {
        return Err(ApiError::NotFound("No profile photo".into()));
    };

    let bucket = bucket_name_for_tenant(&state, &tenant);
    let output = state
        .storage
        .get_object()
        .bucket(&bucket)
        .key(&key)
        .send()
        .await
        .map_err(|_| ApiError::NotFound("No profile photo".into()))?;

    let collected = output
        .body
        .collect()
        .await
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("reading avatar bytes: {err}")))?;

    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                content_type.unwrap_or_else(|| "application/octet-stream".to_owned()),
            ),
            (header::CACHE_CONTROL, "public, max-age=300".to_owned()),
        ],
        collected.into_bytes(),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_supported_image_formats() {
        assert_eq!(
            detect_image_format(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(("image/jpeg", "jpg"))
        );
        assert_eq!(
            detect_image_format(b"\x89PNG\r\n\x1a\n\x00\x00"),
            Some(("image/png", "png"))
        );
        assert_eq!(
            detect_image_format(b"RIFF\x24\x00\x00\x00WEBP"),
            Some(("image/webp", "webp"))
        );
        assert_eq!(detect_image_format(b"<html>not an image</html>"), None);
        assert_eq!(detect_image_format(&[]), None);
    }
}
