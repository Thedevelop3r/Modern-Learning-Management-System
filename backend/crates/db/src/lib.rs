//! PostgreSQL pool helpers and migrations.
//!
//! Migrations live in `backend/migrations/control` (global control database)
//! and `backend/migrations/tenant` (applied to every tenant database). They are
//! embedded at compile time.

use std::time::Duration;

use mlms_config::DatabaseSettings;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

pub static CONTROL_MIGRATOR: Migrator = sqlx::migrate!("../../migrations/control");
pub static TENANT_MIGRATOR: Migrator = sqlx::migrate!("../../migrations/tenant");

/// Builds a pool without connecting, so services can start (and report
/// "not ready") while the database is still unavailable.
pub fn connect_lazy(settings: &DatabaseSettings) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(settings.max_connections)
        .acquire_timeout(Duration::from_secs(settings.acquire_timeout_secs))
        .connect_lazy(&settings.url)
}

/// Connection details for one tenant database.
pub struct TenantConnection<'a> {
    pub host: &'a str,
    pub port: u16,
    pub database: &'a str,
    pub role: &'a str,
    pub password: &'a str,
}

/// Builds a small, lazily connecting pool for a tenant database. Idle
/// connections are closed quickly because a service may hold pools for many
/// tenants.
pub fn connect_tenant_lazy(conn: &TenantConnection<'_>, max_connections: u32) -> PgPool {
    let options = PgConnectOptions::new()
        .host(conn.host)
        .port(conn.port)
        .database(conn.database)
        .username(conn.role)
        .password(conn.password);

    PgPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(0)
        .idle_timeout(Duration::from_secs(60))
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy_with(options)
}

/// Returns `Ok(())` when a connection can be acquired and a trivial query runs.
pub async fn ping(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT 1").execute(pool).await.map(|_| ())
}
