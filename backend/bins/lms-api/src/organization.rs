//! Organisation profile values used across the tenant (PLAN.md §6).

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::structure::normalise_code;

/// Logos are small; a generous ceiling against abuse, not a real limit.
const MAX_LOGO_BYTES: i64 = 5 * 1024 * 1024;
const LOGO_CONTENT_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/svg+xml"];
const LOGO_UPLOAD_URL_TTL: Duration = Duration::from_secs(15 * 60);
const LOGO_DOWNLOAD_URL_TTL: Duration = Duration::from_secs(5 * 60);
const HEX_COLOR: &str = "a 6-digit hex colour such as #0B5FFF";

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_organization, update_organization))
        .routes(routes!(request_logo_upload, delete_logo))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Organization {
    #[schema(example = "hps")]
    pub slug: String,
    pub name: String,
    /// Short code used as `{ORG}` in account templates.
    #[schema(example = "HPS")]
    pub code: Option<String>,
    /// Short-lived; re-fetch the organisation to get a fresh one.
    pub logo_url: Option<String>,
    #[schema(example = "#0B5FFF")]
    pub primary_color: Option<String>,
    #[schema(example = "#F2A900")]
    pub secondary_color: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct OrganizationBody {
    /// 1–16 letters, digits and hyphens (upper-cased); omit to leave
    /// unchanged, `null` to clear it.
    #[schema(example = "HPS")]
    #[serde(default, deserialize_with = "deserialize_some")]
    pub code: Option<Option<String>>,
    /// A 6-digit hex colour; omit to leave unchanged, `null` to clear it.
    #[schema(example = "#0B5FFF")]
    #[serde(default, deserialize_with = "deserialize_some")]
    pub primary_color: Option<Option<String>>,
    #[schema(example = "#F2A900")]
    #[serde(default, deserialize_with = "deserialize_some")]
    pub secondary_color: Option<Option<String>>,
}

/// Wraps a present field's value in `Some`, so a missing field (left `None`
/// by `#[serde(default)]`) is distinguishable from an explicit `null`
/// (`Some(None)`) — otherwise both look identical to a `PATCH` and an
/// omitted `code` would silently clear it.
fn deserialize_some<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(sqlx::FromRow)]
struct ProfileRow {
    code: Option<String>,
    logo_object_key: Option<String>,
    primary_color: Option<String>,
    secondary_color: Option<String>,
}

async fn profile_row(conn: &mut sqlx::PgConnection) -> Result<ProfileRow, ApiError> {
    Ok(sqlx::query_as(
        "SELECT code, logo_object_key, primary_color, secondary_color FROM organization_profile",
    )
    .fetch_one(conn)
    .await?)
}

async fn organization(
    state: &AppState,
    access: &Access,
    row: ProfileRow,
) -> Result<Organization, ApiError> {
    let record = &access.user.tenant.record;
    let logo_url = match row.logo_object_key {
        Some(key) => {
            let bucket_name = crate::storage::bucket_name(state, access);
            Some(
                mlms_storage::presign_download(
                    &state.storage,
                    &bucket_name,
                    &key,
                    LOGO_DOWNLOAD_URL_TTL,
                )
                .await
                .map_err(ApiError::Internal)?,
            )
        }
        None => None,
    };
    Ok(Organization {
        slug: record.context.slug.clone(),
        name: record.name.clone(),
        code: row.code,
        logo_url,
        primary_color: row.primary_color,
        secondary_color: row.secondary_color,
    })
}

fn normalise_color(color: &str) -> Result<String, ApiError> {
    let color = color.trim();
    let valid = color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if !valid {
        return Err(ApiError::Unprocessable(format!(
            "Colours must be {HEX_COLOR}"
        )));
    }
    Ok(color.to_ascii_uppercase())
}

#[utoipa::path(
    get,
    path = "/v1/organization",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The organisation", body = Organization)
    )
)]
async fn get_organization(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<Organization>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let row = profile_row(&mut conn).await?;
    Ok(Json(organization(&state, &access, row).await?))
}

#[utoipa::path(
    patch,
    path = "/v1/organization",
    tag = "administration",
    security(("bearer" = [])),
    request_body = OrganizationBody,
    responses(
        (status = 200, description = "Updated", body = Organization),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid code or colour", body = ProblemDetails)
    )
)]
async fn update_organization(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<OrganizationBody>,
) -> Result<Json<Organization>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;

    let mut tx = access.db().begin().await?;
    let current = profile_row(&mut tx).await?;
    let code = match body.code {
        // Omitted: leave the existing value untouched.
        None => current.code,
        // Present: `null` clears it, a string sets it (after validation).
        Some(raw) => raw.as_deref().map(normalise_code).transpose()?,
    };
    let primary_color = match body.primary_color {
        None => current.primary_color,
        Some(raw) => raw.as_deref().map(normalise_color).transpose()?,
    };
    let secondary_color = match body.secondary_color {
        None => current.secondary_color,
        Some(raw) => raw.as_deref().map(normalise_color).transpose()?,
    };
    sqlx::query(
        "UPDATE organization_profile \
         SET code = $1, primary_color = $2, secondary_color = $3, updated_at = now()",
    )
    .bind(&code)
    .bind(&primary_color)
    .bind(&secondary_color)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "organization.updated",
        "organization",
        &access.user.tenant.record.context.slug,
        json!({ "code": code, "primary_color": primary_color, "secondary_color": secondary_color }),
    )
    .await?;
    tx.commit().await?;
    let row = ProfileRow {
        code,
        logo_object_key: current.logo_object_key,
        primary_color,
        secondary_color,
    };
    Ok(Json(organization(&state, &access, row).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RequestLogoUploadBody {
    #[schema(example = "logo.png")]
    pub file_name: String,
    #[schema(example = "image/png")]
    pub content_type: String,
    pub file_size: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogoUpload {
    pub upload_url: String,
    pub expires_in: u64,
}

/// Requests a presigned URL to replace the organisation's logo. The old
/// object (if any) is replaced immediately, before the upload itself
/// completes -- the same optimistic-metadata shape a lesson file upload
/// already uses -- since there's nothing else that could still reference
/// the old key afterward.
#[utoipa::path(
    post,
    path = "/v1/organization/logo",
    tag = "administration",
    security(("bearer" = [])),
    request_body = RequestLogoUploadBody,
    responses(
        (status = 201, description = "Upload URL", body = LogoUpload),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid file_name or content_type", body = ProblemDetails)
    )
)]
async fn request_logo_upload(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<RequestLogoUploadBody>,
) -> Result<(StatusCode, Json<LogoUpload>), ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let file_name = body.file_name.trim();
    if file_name.is_empty() || file_name.chars().count() > 255 {
        return Err(ApiError::Unprocessable("Invalid file_name".into()));
    }
    let content_type = body.content_type.trim();
    if !LOGO_CONTENT_TYPES.contains(&content_type) {
        return Err(ApiError::Unprocessable(format!(
            "content_type must be one of: {}",
            LOGO_CONTENT_TYPES.join(", ")
        )));
    }
    if !(0..=MAX_LOGO_BYTES).contains(&body.file_size) {
        return Err(ApiError::Unprocessable(format!(
            "file_size must be 0-{MAX_LOGO_BYTES} bytes"
        )));
    }

    let safe_name = crate::storage::safe_file_name(file_name);
    let key = format!("org/branding/{}-{safe_name}", new_id());
    let bucket_name = crate::storage::bucket_name(&state, &access);

    let mut tx = access.db().begin().await?;
    let previous_key: Option<String> =
        sqlx::query_scalar("SELECT logo_object_key FROM organization_profile")
            .fetch_one(&mut *tx)
            .await?;
    sqlx::query(
        "UPDATE organization_profile \
         SET logo_object_key = $1, logo_content_type = $2, updated_at = now()",
    )
    .bind(&key)
    .bind(content_type)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "organization.logo_updated",
        "organization",
        &access.user.tenant.record.context.slug,
        json!({}),
    )
    .await?;
    tx.commit().await?;

    if let Some(previous_key) = previous_key
        && let Err(err) =
            mlms_storage::delete_object(&state.storage, &bucket_name, &previous_key).await
    {
        tracing::warn!(error = %err, key = previous_key, "leaving an orphaned object after replacing the organisation logo");
    }

    let upload_url = mlms_storage::presign_upload(
        &state.storage,
        &bucket_name,
        &key,
        content_type,
        LOGO_UPLOAD_URL_TTL,
    )
    .await
    .map_err(ApiError::Internal)?;
    Ok((
        StatusCode::CREATED,
        Json(LogoUpload {
            upload_url,
            expires_in: LOGO_UPLOAD_URL_TTL.as_secs(),
        }),
    ))
}

/// Removes the organisation's logo, if it has one.
#[utoipa::path(
    delete,
    path = "/v1/organization/logo",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails)
    )
)]
async fn delete_logo(
    State(state): State<AppState>,
    access: Access,
) -> Result<StatusCode, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let previous_key: Option<String> =
        sqlx::query_scalar("SELECT logo_object_key FROM organization_profile")
            .fetch_one(&mut *tx)
            .await?;
    sqlx::query(
        "UPDATE organization_profile \
         SET logo_object_key = NULL, logo_content_type = NULL, updated_at = now()",
    )
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "organization.logo_removed",
        "organization",
        &access.user.tenant.record.context.slug,
        json!({}),
    )
    .await?;
    tx.commit().await?;

    if let Some(previous_key) = previous_key {
        let bucket_name = crate::storage::bucket_name(&state, &access);
        if let Err(err) =
            mlms_storage::delete_object(&state.storage, &bucket_name, &previous_key).await
        {
            tracing::warn!(error = %err, key = previous_key, "leaving an orphaned object after removing the organisation logo");
        }
    }
    Ok(StatusCode::NO_CONTENT)
}
