//! Standalone self-hosted setup endpoints (`GET /v1/public/setup-status` and
//! `POST /v1/public/setup`), mounted outside the tenant-resolution middleware.
//!
//! When `deployment.mode = "standalone"` and no organisation has been
//! provisioned yet (neither via `migrator bootstrap-standalone` nor via a
//! previous wizard run), these endpoints allow the institution's first
//! administrator to initialize the instance from the browser. Once an
//! organisation exists, `POST /v1/public/setup` is permanently locked.

use anyhow::Context;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use mlms_config::{DeploymentMode, ObjectStorageSettings, TenantDatabaseSettings};
use mlms_core::{TenantId, new_id};
use mlms_db::{TENANT_MIGRATOR, TenantConnection};
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_secrets::SecretBox;
use mlms_storage::S3Client;
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, PgPool};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;

const TENANT_DB_PASSWORD_LEN: usize = 32;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(setup_status))
        .routes(routes!(run_setup))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetupStatus {
    /// `"standalone"` or `"multi_tenant"`.
    pub mode: String,
    /// `true` once at least one organisation exists in the control database.
    pub initialized: bool,
    /// `true` when `POST /v1/public/setup` requires a one-time setup token.
    pub requires_setup_token: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetupRequest {
    #[schema(example = "Al-Noor Academy")]
    pub org_name: String,
    #[serde(default)]
    #[schema(example = "al-noor")]
    pub org_slug: Option<String>,
    /// `school`, `college`, or `university`.
    #[serde(default = "default_kind")]
    pub org_kind: String,
    /// Two-letter ISO 3166-1 country code.
    #[serde(default = "default_country")]
    pub country_code: String,
    #[serde(default = "default_timezone")]
    pub timezone: String,
    #[serde(default = "default_locale")]
    pub default_locale: String,
    #[schema(example = "admin@alnoor.edu")]
    pub owner_email: String,
    #[schema(example = "Principal Admin")]
    pub owner_name: String,
    pub owner_password: String,
    /// Required when the server configured or generated a one-time setup token.
    #[serde(default)]
    pub setup_token: Option<String>,
}

fn default_kind() -> String {
    "school".to_owned()
}
fn default_country() -> String {
    "US".to_owned()
}
fn default_timezone() -> String {
    "UTC".to_owned()
}
fn default_locale() -> String {
    "en".to_owned()
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetupResponse {
    pub tenant_id: Uuid,
    pub slug: String,
    pub org_name: String,
    pub owner_email: String,
}

/// Reports the deployment mode and whether initial standalone setup is needed.
#[utoipa::path(
    get,
    path = "/v1/public/setup-status",
    tag = "tenant",
    responses(
        (status = 200, description = "Deployment mode and setup state", body = SetupStatus)
    )
)]
async fn setup_status(State(state): State<AppState>) -> Result<Json<SetupStatus>, ApiError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM organizations")
        .fetch_one(&state.control)
        .await?;
    let initialized = count > 0;
    let mode = match state.deployment_mode {
        DeploymentMode::Standalone => "standalone",
        DeploymentMode::MultiTenant => "multi_tenant",
    };
    Ok(Json(SetupStatus {
        mode: mode.to_owned(),
        initialized,
        requires_setup_token: state.deployment_mode.is_standalone()
            && !initialized
            && state.setup_token.is_some(),
    }))
}

/// One-time standalone instance initialization. Permanently locked once an
/// organisation exists.
#[utoipa::path(
    post,
    path = "/v1/public/setup",
    tag = "tenant",
    request_body = SetupRequest,
    responses(
        (status = 201, description = "Standalone organisation initialized", body = SetupResponse),
        (status = 403, description = "Invalid setup token", body = ProblemDetails),
        (status = 404, description = "Not running in standalone mode", body = ProblemDetails),
        (status = 409, description = "Instance is already initialized", body = ProblemDetails),
        (status = 422, description = "Invalid setup parameters", body = ProblemDetails)
    )
)]
async fn run_setup(
    State(state): State<AppState>,
    Json(body): Json<SetupRequest>,
) -> Result<(StatusCode, Json<SetupResponse>), ApiError> {
    if !state.deployment_mode.is_standalone() {
        return Err(ApiError::NotFound(
            "Standalone setup is only available when deployment.mode = standalone".into(),
        ));
    }

    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM organizations")
        .fetch_one(&state.control)
        .await?;
    if existing > 0 {
        return Err(ApiError::Conflict(
            "This instance has already been initialized".into(),
        ));
    }

    if let Some(expected) = state.setup_token.as_deref() {
        let provided = body.setup_token.as_deref().unwrap_or_default();
        if !constant_time_eq(expected.as_bytes(), provided.as_bytes()) {
            return Err(ApiError::Forbidden("Invalid setup token".into()));
        }
    }

    let org_name = body.org_name.trim().to_owned();
    if org_name.is_empty() || org_name.len() > 120 {
        return Err(ApiError::Unprocessable(
            "Organisation name must be between 1 and 120 characters".into(),
        ));
    }
    let org_kind = body.org_kind.trim().to_ascii_lowercase();
    if !matches!(org_kind.as_str(), "school" | "college" | "university") {
        return Err(ApiError::Unprocessable(
            "Organisation kind must be school, college, or university".into(),
        ));
    }
    let country_code = body.country_code.trim().to_ascii_uppercase();
    if country_code.len() != 2 || !country_code.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(ApiError::Unprocessable(
            "Country code must be a two-letter ISO code (e.g. US, PK, GB)".into(),
        ));
    }
    let owner_email = body.owner_email.trim().to_ascii_lowercase();
    if !owner_email.contains('@') || owner_email.len() < 5 {
        return Err(ApiError::Unprocessable("Enter a valid owner email".into()));
    }
    let owner_name = body.owner_name.trim().to_owned();
    if owner_name.is_empty() {
        return Err(ApiError::Unprocessable("Enter the owner's display name".into()));
    }
    if body.owner_password.len() < 8 {
        return Err(ApiError::Unprocessable(
            "Owner password must be at least 8 characters".into(),
        ));
    }

    let slug = derive_slug(body.org_slug.as_deref(), &org_name);
    let result = provision_standalone_organization(
        &state.control,
        &state.tenant_databases,
        &state.object_storage,
        &state.region,
        &state.secrets,
        &state.storage,
        &StandaloneProvisionInput {
            org_name: &org_name,
            slug: &slug,
            org_kind: &org_kind,
            country_code: &country_code,
            timezone: body.timezone.trim(),
            default_locale: body.default_locale.trim(),
            owner_email: &owner_email,
            owner_name: &owner_name,
            owner_password: &body.owner_password,
        },
    )
    .await
    .map_err(ApiError::Internal)?;

    state.registry.clear_cached_records().await;

    Ok((
        StatusCode::CREATED,
        Json(SetupResponse {
            tenant_id: result.tenant_id.as_uuid(),
            slug: result.slug,
            org_name,
            owner_email,
        }),
    ))
}

pub struct StandaloneProvisionInput<'a> {
    pub org_name: &'a str,
    pub slug: &'a str,
    pub org_kind: &'a str,
    pub country_code: &'a str,
    pub timezone: &'a str,
    pub default_locale: &'a str,
    pub owner_email: &'a str,
    pub owner_name: &'a str,
    pub owner_password: &'a str,
}

pub struct StandaloneProvisionResult {
    pub tenant_id: TenantId,
    pub slug: String,
}

/// Provisions a standalone organisation directly without `provisioner`:
/// creates the `organizations` and `tenant_resources` rows, provisions its
/// Postgres role and database, runs tenant migrations, ensures its S3 bucket,
/// and seeds the initial `owner` user.
pub async fn provision_standalone_organization(
    control: &PgPool,
    tenant_dbs: &TenantDatabaseSettings,
    object_storage: &ObjectStorageSettings,
    region: &str,
    secrets: &SecretBox,
    storage: &S3Client,
    input: &StandaloneProvisionInput<'_>,
) -> anyhow::Result<StandaloneProvisionResult> {
    let tenant_id = TenantId::new();
    let db_ident = format!("tenant_{}", tenant_id.as_uuid().simple());
    let bucket = mlms_storage::tenant_bucket_name(&object_storage.bucket_prefix, tenant_id);
    let db_password = mlms_secrets::generate_password(TENANT_DB_PASSWORD_LEN);
    let sealed_password = secrets.seal_str(&db_password);
    let password_hash = mlms_auth::hash_password(input.owner_password)
        .map_err(|err| anyhow::anyhow!("hashing owner password: {err}"))?;

    let mut tx = control.begin().await?;
    sqlx::query(
        "INSERT INTO organizations \
           (id, slug, name, kind, country_code, timezone, default_locale, status) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'active')",
    )
    .bind(tenant_id.as_uuid())
    .bind(input.slug)
    .bind(input.org_name)
    .bind(input.org_kind)
    .bind(input.country_code)
    .bind(if input.timezone.is_empty() {
        "UTC"
    } else {
        input.timezone
    })
    .bind(if input.default_locale.is_empty() {
        "en"
    } else {
        input.default_locale
    })
    .execute(&mut *tx)
    .await
    .context("inserting standalone organisation")?;

    sqlx::query(
        "INSERT INTO tenant_resources \
           (tenant_id, region, database_host, database_port, database_name, database_role, \
            database_password_sealed, bucket) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(tenant_id.as_uuid())
    .bind(region)
    .bind(&tenant_dbs.host)
    .bind(i32::from(tenant_dbs.port))
    .bind(&db_ident)
    .bind(&db_ident)
    .bind(&sealed_password)
    .bind(&bucket)
    .execute(&mut *tx)
    .await
    .context("inserting standalone tenant resources")?;
    tx.commit().await?;

    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&tenant_dbs.admin_url)
        .await
        .context("connecting to Postgres admin database")?;

    ensure_role(&admin, &db_ident, &db_password)
        .await
        .context("creating tenant database role")?;
    ensure_database(&admin, &db_ident, &db_ident)
        .await
        .context("creating tenant database")?;
    admin.close().await;

    let tenant_pool = mlms_db::connect_tenant_lazy(
        &TenantConnection {
            host: &tenant_dbs.host,
            port: tenant_dbs.port,
            database: &db_ident,
            role: &db_ident,
            password: &db_password,
        },
        2,
    );

    let init_result: anyhow::Result<()> = async {
        TENANT_MIGRATOR
            .run(&tenant_pool)
            .await
            .context("running tenant migrations")?;

        if let Err(err) = mlms_storage::ensure_bucket(storage, &bucket).await {
            tracing::warn!(%bucket, error = %err, "ensuring standalone tenant bucket failed; continuing");
        }

        let mut ttx = tenant_pool.begin().await?;
        let user_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (id, email, display_name, password_hash) VALUES ($1, $2, $3, $4) \
             ON CONFLICT ((lower(email))) DO UPDATE SET updated_at = users.updated_at \
             RETURNING id",
        )
        .bind(new_id())
        .bind(input.owner_email)
        .bind(input.owner_name)
        .bind(&password_hash)
        .fetch_one(&mut *ttx)
        .await?;
        sqlx::query(
            "INSERT INTO role_assignments (id, user_id, role, scope_type) \
             VALUES ($1, $2, 'owner', 'organization') ON CONFLICT DO NOTHING",
        )
        .bind(new_id())
        .bind(user_id)
        .execute(&mut *ttx)
        .await?;
        ttx.commit().await?;
        Ok(())
    }
    .await;
    tenant_pool.close().await;
    init_result?;

    Ok(StandaloneProvisionResult {
        tenant_id,
        slug: input.slug.to_owned(),
    })
}

async fn ensure_role(admin: &PgPool, role: &str, password: &str) -> anyhow::Result<()> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
            .bind(role)
            .fetch_one(admin)
            .await?;
    let verb = if exists { "ALTER" } else { "CREATE" };
    let sql = format!(
        "{verb} ROLE {} WITH LOGIN PASSWORD {}",
        quote_ident(role),
        quote_literal(password)
    );
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(admin).await?;
    Ok(())
}

async fn ensure_database(admin: &PgPool, database: &str, owner: &str) -> anyhow::Result<()> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(database)
            .fetch_one(admin)
            .await?;
    if !exists {
        let sql = format!(
            "CREATE DATABASE {} OWNER {}",
            quote_ident(database),
            quote_ident(owner)
        );
        sqlx::raw_sql(AssertSqlSafe(sql)).execute(admin).await?;
    }
    let sql = format!(
        "REVOKE ALL ON DATABASE {} FROM PUBLIC",
        quote_ident(database)
    );
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(admin).await?;
    Ok(())
}

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

fn quote_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn derive_slug(explicit: Option<&str>, org_name: &str) -> String {
    let source = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(org_name);
    let mut slug = String::with_capacity(source.len());
    let mut last_dash = true;
    for ch in source.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && slug.len() < 48 {
            slug.push('-');
            last_dash = true;
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "main".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_clean_slugs() {
        assert_eq!(derive_slug(None, "Al-Noor Academy"), "al-noor-academy");
        assert_eq!(derive_slug(Some("  HPS 2026 "), "Ignored"), "hps-2026");
        assert_eq!(derive_slug(None, "!!!"), "main");
    }

    #[test]
    fn constant_time_eq_checks_exact_match() {
        assert!(constant_time_eq(b"secret-123", b"secret-123"));
        assert!(!constant_time_eq(b"secret-123", b"secret-124"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }
}
