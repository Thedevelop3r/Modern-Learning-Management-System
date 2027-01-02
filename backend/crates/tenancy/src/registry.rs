//! Resolves request hosts to tenants and hands out per-tenant database pools.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use mlms_config::TenantDatabaseSettings;
use mlms_core::TenantId;
use mlms_db::TenantConnection;
use mlms_secrets::SecretBox;
use sqlx::PgPool;
use uuid::Uuid;

use crate::cache::ExpiringCache;
use crate::{TenantContext, TenantHost, classify_host};

/// How long an active tenant's record is served from memory. Changes such as
/// suspension take effect within this window (event-driven invalidation over
/// NATS comes later).
const ACTIVE_RECORD_TTL: Duration = Duration::from_secs(60);
const MAX_CACHED_RECORDS: usize = 100_000;
const MAX_TENANT_POOLS: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TenantStatus {
    Provisioning,
    Active,
    Suspended,
    Failed,
}

impl TenantStatus {
    fn parse(value: &str) -> anyhow::Result<Self> {
        Ok(match value {
            "provisioning" => TenantStatus::Provisioning,
            "active" => TenantStatus::Active,
            "suspended" => TenantStatus::Suspended,
            "failed" => TenantStatus::Failed,
            other => anyhow::bail!("unknown organisation status {other:?}"),
        })
    }
}

/// Public facts about a tenant, as needed for request handling.
#[derive(Debug, Clone)]
pub struct TenantRecord {
    pub context: TenantContext,
    pub name: String,
    pub kind: String,
    pub default_locale: String,
    pub status: TenantStatus,
}

#[derive(sqlx::FromRow)]
struct OrganizationRow {
    id: Uuid,
    slug: String,
    name: String,
    kind: String,
    default_locale: String,
    status: String,
}

#[derive(sqlx::FromRow)]
struct ResourcesRow {
    database_host: String,
    database_port: i32,
    database_name: String,
    database_role: String,
    database_password_sealed: String,
}

pub struct TenantRegistry {
    control: PgPool,
    platform_domain: String,
    secrets: SecretBox,
    max_connections_per_tenant: u32,
    standalone: bool,
    active_records: ExpiringCache<String, Arc<TenantRecord>>,
    pools: ExpiringCache<TenantId, PgPool>,
}

impl TenantRegistry {
    pub fn new(
        control: PgPool,
        platform_domain: impl Into<String>,
        secrets: SecretBox,
        tenant_databases: &TenantDatabaseSettings,
    ) -> Self {
        Self {
            control,
            platform_domain: platform_domain.into(),
            secrets,
            max_connections_per_tenant: tenant_databases.max_connections_per_tenant,
            standalone: false,
            active_records: ExpiringCache::time_to_live(ACTIVE_RECORD_TTL, MAX_CACHED_RECORDS),
            pools: ExpiringCache::time_to_idle(
                Duration::from_secs(tenant_databases.pool_idle_secs),
                MAX_TENANT_POOLS,
            ),
        }
    }

    /// Enables standalone single-organisation mode, where any request host
    /// resolves directly to the single provisioned organisation without
    /// subdomain or custom-domain matching.
    pub fn with_standalone(mut self, standalone: bool) -> Self {
        self.standalone = standalone;
        self
    }

    /// Resolves a `Host` header value to a tenant.
    ///
    /// Only active tenants are cached, so an organisation that has just been
    /// provisioned becomes reachable immediately.
    pub async fn resolve_host(&self, host: &str) -> anyhow::Result<Option<Arc<TenantRecord>>> {
        if self.standalone {
            return self.resolve_standalone().await;
        }
        let Some(tenant_host) = classify_host(host, &self.platform_domain) else {
            return Ok(None);
        };
        let key = match &tenant_host {
            TenantHost::Platform { slug } => format!("slug:{slug}"),
            TenantHost::Custom { hostname } => format!("host:{hostname}"),
        };
        if let Some(record) = self.active_records.get(&key) {
            return Ok(Some(record));
        }

        let row: Option<OrganizationRow> = match &tenant_host {
            TenantHost::Platform { slug } => {
                sqlx::query_as(
                    "SELECT id, slug, name, kind, default_locale, status \
                     FROM organizations WHERE slug = $1 AND status <> 'pending_verification'",
                )
                .bind(slug)
                .fetch_optional(&self.control)
                .await
            }
            TenantHost::Custom { hostname } => {
                sqlx::query_as(
                    "SELECT o.id, o.slug, o.name, o.kind, o.default_locale, o.status \
                     FROM domains d JOIN organizations o ON o.id = d.tenant_id \
                     WHERE d.hostname = $1 AND d.status = 'active' \
                       AND o.status <> 'pending_verification'",
                )
                .bind(hostname)
                .fetch_optional(&self.control)
                .await
            }
        }
        .context("looking up tenant")?;

        self.cache_row(key, row)
    }

    async fn resolve_standalone(&self) -> anyhow::Result<Option<Arc<TenantRecord>>> {
        const KEY: &str = "standalone";
        if let Some(record) = self.active_records.get(&KEY.to_owned()) {
            return Ok(Some(record));
        }
        let row: Option<OrganizationRow> = sqlx::query_as(
            "SELECT id, slug, name, kind, default_locale, status \
             FROM organizations WHERE status <> 'pending_verification' \
             ORDER BY created_at ASC LIMIT 1",
        )
        .fetch_optional(&self.control)
        .await
        .context("looking up standalone organisation")?;

        self.cache_row(KEY.to_owned(), row)
    }

    fn cache_row(
        &self,
        key: String,
        row: Option<OrganizationRow>,
    ) -> anyhow::Result<Option<Arc<TenantRecord>>> {
        let Some(row) = row else {
            return Ok(None);
        };
        let record = Arc::new(TenantRecord {
            context: TenantContext {
                tenant_id: TenantId::from_uuid(row.id),
                slug: row.slug,
            },
            name: row.name,
            kind: row.kind,
            default_locale: row.default_locale,
            status: TenantStatus::parse(&row.status)?,
        });
        if record.status == TenantStatus::Active {
            self.active_records.insert(key, record.clone());
        }
        Ok(Some(record))
    }

    /// Drops a cached custom domain, so a removed domain stops resolving in
    /// this process at once (other processes follow within the cache TTL).
    pub async fn forget_custom_domain(&self, hostname: &str) {
        self.active_records.invalidate(&format!("host:{hostname}"));
    }

    /// Drops a cached slug's record, e.g. on an [`events::TenantEvents`]
    /// notification that its status changed, so this process reflects it at
    /// once instead of waiting out the cache TTL.
    ///
    /// [`events::TenantEvents`]: crate::events::TenantEvents
    pub async fn forget_slug(&self, slug: &str) {
        self.active_records.invalidate(&format!("slug:{slug}"));
    }

    /// Drops every cached tenant and custom-domain record, e.g. after a
    /// pub/sub reconnect so no status or domain change missed during the
    /// disconnect survives in memory.
    pub async fn clear_cached_records(&self) {
        self.active_records.clear();
    }

    /// Returns the pool for a tenant's own database, creating it on first use.
    /// Pools idle for longer than the configured period are dropped.
    /// Two first uses racing may both build a pool (pools connect lazily, so
    /// that only costs a lookup); the later one is kept.
    pub async fn pool(&self, tenant_id: TenantId) -> anyhow::Result<PgPool> {
        if let Some(pool) = self.pools.get(&tenant_id) {
            return Ok(pool);
        }
        let pool = self.connect(tenant_id).await?;
        self.pools.insert(tenant_id, pool.clone());
        Ok(pool)
    }

    async fn connect(&self, tenant_id: TenantId) -> anyhow::Result<PgPool> {
        let row: ResourcesRow = sqlx::query_as(
            "SELECT database_host, database_port, database_name, database_role, \
                    database_password_sealed \
             FROM tenant_resources WHERE tenant_id = $1",
        )
        .bind(tenant_id.as_uuid())
        .fetch_optional(&self.control)
        .await
        .context("loading tenant resources")?
        .with_context(|| format!("tenant {tenant_id} has no allocated resources"))?;

        let password = self
            .secrets
            .open_str(&row.database_password_sealed)
            .context("unsealing tenant database password")?;
        let port = u16::try_from(row.database_port).context("invalid tenant database port")?;

        Ok(mlms_db::connect_tenant_lazy(
            &TenantConnection {
                host: &row.database_host,
                port,
                database: &row.database_name,
                role: &row.database_role,
                password: &password,
            },
            self.max_connections_per_tenant,
        ))
    }
}
