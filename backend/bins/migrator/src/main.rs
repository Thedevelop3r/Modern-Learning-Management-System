//! `migrator`: applies schema migrations (PLAN.md §5).
//!
//! ```text
//! migrator control                                  # the global control database
//! migrator tenants [--canary N] [--batch-size N]    # every provisioned (active or suspended) tenant database
//! ```
//!
//! Tenant migrations must be backward compatible (expand → migrate →
//! contract). `tenants` migrates a small canary batch first (oldest tenants,
//! for a deterministic rollout): if any of them fail, the rollout stops
//! before touching the rest, so a migration that's wrong for some tenant's
//! data is caught on a handful of tenants rather than the whole fleet. Past
//! the canary, tenants are migrated in batches only for clearer progress
//! logging — a failure in one tenant never stops the others, matching the
//! per-tenant isolation the rest of the platform already relies on.

use anyhow::{Context, bail};
use mlms_config::Settings;
use mlms_core::{TenantId, new_id};
use mlms_db::{CONTROL_MIGRATOR, TENANT_MIGRATOR, TenantConnection};
use mlms_secrets::SecretBox;
use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

const SERVICE: &str = "migrator";
const DEFAULT_CANARY: usize = 5;
const DEFAULT_BATCH_SIZE: usize = 50;
const TENANT_DB_PASSWORD_LEN: usize = 32;

const USAGE: &str = "Applies control and tenant database migrations

Usage:
  migrator control
      Migrates the global control database.
  migrator tenants [--canary N] [--batch-size N]
      Migrates every active or suspended tenant database.
      --canary N      Oldest tenants migrated first; the rollout stops here
                      if any fail. 0 skips the gate (default 5).
      --batch-size N  Remaining tenants migrated in groups of this size, for
                      progress logging (default 50).
  migrator bootstrap-standalone
      Migrates the control database and, if MLMS_STANDALONE__OWNER_EMAIL and
      MLMS_STANDALONE__OWNER_PASSWORD are set, idempotently initializes the
      standalone organisation and its owner account (or migrates the existing
      standalone tenant database if already initialized).";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Control,
    Tenants { canary: usize, batch_size: usize },
    BootstrapStandalone,
}

/// Parses `control`, `tenants [--canary N] [--batch-size N]`, or
/// `bootstrap-standalone`. `Ok(None)` means help was asked for.
fn parse_args(args: impl IntoIterator<Item = String>) -> anyhow::Result<Option<Command>> {
    let mut args = args.into_iter();
    let command = match args.next().as_deref() {
        None | Some("-h" | "--help" | "help") => return Ok(None),
        Some("control") => Command::Control,
        Some("bootstrap-standalone") => Command::BootstrapStandalone,
        Some("tenants") => Command::Tenants {
            canary: DEFAULT_CANARY,
            batch_size: DEFAULT_BATCH_SIZE,
        },
        Some(other) => bail!(
            "unknown command `{other}`

{USAGE}"
        ),
    };
    let Command::Tenants {
        mut canary,
        mut batch_size,
    } = command
    else {
        if let Some(extra) = args.next() {
            bail!(
                "unexpected argument `{extra}`

{USAGE}"
            );
        }
        return Ok(Some(command));
    };
    while let Some(arg) = args.next() {
        if matches!(arg.as_str(), "-h" | "--help") {
            return Ok(None);
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag.to_owned(), Some(value.to_owned())),
            None => (arg, None),
        };
        let target = match flag.as_str() {
            "--canary" => &mut canary,
            "--batch-size" => &mut batch_size,
            _ => bail!(
                "unexpected argument `{flag}`

{USAGE}"
            ),
        };
        let value = match inline {
            Some(value) => value,
            None => args
                .next()
                .with_context(|| format!("`{flag}` needs a value"))?,
        };
        *target = value
            .parse()
            .with_context(|| format!("`{flag}` must be a whole number, got `{value}`"))?;
    }
    Ok(Some(Command::Tenants { canary, batch_size }))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct TenantDatabase {
    tenant_id: Uuid,
    database_host: String,
    database_port: i32,
    database_name: String,
    database_role: String,
    database_password_sealed: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::load(0).context("loading configuration")?;
    mlms_telemetry::init(SERVICE, settings.environment.json_logs());

    let control = mlms_db::connect_lazy(&settings.control_database)
        .context("configuring control database pool")?;

    let Some(command) = parse_args(std::env::args().skip(1))? else {
        println!("{USAGE}");
        return Ok(());
    };
    match command {
        Command::Control => {
            CONTROL_MIGRATOR
                .run(&control)
                .await
                .context("migrating control database")?;
            tracing::info!("control database migrated");
        }
        Command::Tenants { canary, batch_size } => {
            migrate_tenants(&control, &settings, canary, batch_size).await?
        }
        Command::BootstrapStandalone => {
            bootstrap_standalone(&control, &settings).await?;
        }
    }
    Ok(())
}

/// Splits tenants (oldest first) into a canary group and the remaining
/// batches. `batch_size` of 0 is treated as 1, so the rollout never stalls.
fn plan_rollout(
    tenants: &[TenantDatabase],
    canary: usize,
    batch_size: usize,
) -> (&[TenantDatabase], Vec<&[TenantDatabase]>) {
    let canary_size = canary.min(tenants.len());
    let (canary_tenants, remaining) = tenants.split_at(canary_size);
    let batches = remaining.chunks(batch_size.max(1)).collect();
    (canary_tenants, batches)
}

async fn migrate_one(tenant: &TenantDatabase, secrets: &SecretBox) -> anyhow::Result<()> {
    let password = secrets.open_str(&tenant.database_password_sealed)?;
    let pool = mlms_db::connect_tenant_lazy(
        &TenantConnection {
            host: &tenant.database_host,
            port: u16::try_from(tenant.database_port)?,
            database: &tenant.database_name,
            role: &tenant.database_role,
            password: &password,
        },
        1,
    );
    let migrated = TENANT_MIGRATOR.run(&pool).await;
    pool.close().await;
    Ok(migrated?)
}

async fn migrate_tenants(
    control: &PgPool,
    settings: &Settings,
    canary: usize,
    batch_size: usize,
) -> anyhow::Result<()> {
    let secrets =
        SecretBox::from_hex(&settings.secrets.encryption_key).context("loading secrets key")?;
    let tenants: Vec<TenantDatabase> = sqlx::query_as(
        "SELECT r.tenant_id, r.database_host, r.database_port, r.database_name, \
                r.database_role, r.database_password_sealed \
         FROM tenant_resources r JOIN organizations o ON o.id = r.tenant_id \
         WHERE o.status IN ('active', 'suspended') \
         ORDER BY r.created_at",
    )
    .fetch_all(control)
    .await
    .context("listing tenant databases")?;

    let (canary_tenants, batches) = plan_rollout(&tenants, canary, batch_size);

    let mut canary_failed = 0_usize;
    for tenant in canary_tenants {
        match migrate_one(tenant, &secrets).await {
            Ok(()) => tracing::info!(tenant_id = %tenant.tenant_id, "tenant migrated (canary)"),
            Err(err) => {
                canary_failed += 1;
                tracing::error!(tenant_id = %tenant.tenant_id, "tenant migration failed (canary): {err:#}");
            }
        }
    }
    if !canary_tenants.is_empty() && canary_failed > 0 {
        bail!(
            "canary migration failed: {canary_failed} of {} canary tenants failed; \
             stopping before the remaining {} tenants",
            canary_tenants.len(),
            tenants.len() - canary_tenants.len()
        );
    }

    let mut failed = 0_usize;
    for (index, batch) in batches.iter().enumerate() {
        for tenant in *batch {
            match migrate_one(tenant, &secrets).await {
                Ok(()) => tracing::info!(tenant_id = %tenant.tenant_id, "tenant migrated"),
                Err(err) => {
                    failed += 1;
                    tracing::error!(tenant_id = %tenant.tenant_id, "tenant migration failed: {err:#}");
                }
            }
        }
        tracing::info!(
            batch = index + 1,
            of = batches.len(),
            size = batch.len(),
            "batch migrated"
        );
    }

    tracing::info!(
        total = tenants.len(),
        failed,
        canary = canary_tenants.len(),
        "tenant migrations finished"
    );
    if failed > 0 {
        bail!(
            "{failed} of {} tenant migrations failed",
            tenants.len() - canary_tenants.len()
        );
    }
    Ok(())
}

async fn bootstrap_standalone(control: &PgPool, settings: &Settings) -> anyhow::Result<()> {
    CONTROL_MIGRATOR
        .run(control)
        .await
        .context("migrating control database")?;
    tracing::info!("control database migrated");

    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM organizations")
        .fetch_one(control)
        .await?;
    if existing > 0 {
        tracing::info!("standalone organisation already exists; migrating tenant database");
        migrate_tenants(control, settings, 0, DEFAULT_BATCH_SIZE).await?;
        return Ok(());
    }

    let (Some(owner_email), Some(owner_password)) = (
        settings
            .standalone
            .owner_email
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        settings
            .standalone
            .owner_password
            .as_deref()
            .filter(|s| !s.is_empty()),
    ) else {
        tracing::info!(
            "standalone mode: no organisation initialized yet and MLMS_STANDALONE__OWNER_EMAIL / \
             MLMS_STANDALONE__OWNER_PASSWORD are not set; complete initial setup at /setup"
        );
        return Ok(());
    };

    let org_name = settings
        .standalone
        .org_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("My Institution");
    let owner_name = settings
        .standalone
        .owner_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Administrator");
    let slug = derive_slug(settings.standalone.org_slug.as_deref(), org_name);

    let secrets =
        SecretBox::from_hex(&settings.secrets.encryption_key).context("loading secrets key")?;
    let tenant_id = TenantId::new();
    let db_ident = format!("tenant_{}", tenant_id.as_uuid().simple());
    let bucket = mlms_storage::tenant_bucket_name(&settings.object_storage.bucket_prefix, tenant_id);
    let db_password = mlms_secrets::generate_password(TENANT_DB_PASSWORD_LEN);
    let sealed_password = secrets.seal_str(&db_password);
    let password_hash = mlms_auth::hash_password(owner_password)
        .map_err(|err| anyhow::anyhow!("hashing owner password: {err}"))?;

    let mut tx = control.begin().await?;
    sqlx::query(
        "INSERT INTO organizations \
           (id, slug, name, kind, country_code, timezone, default_locale, status) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'active')",
    )
    .bind(tenant_id.as_uuid())
    .bind(&slug)
    .bind(org_name)
    .bind(&settings.standalone.org_kind)
    .bind(&settings.standalone.country_code)
    .bind(&settings.standalone.timezone)
    .bind(&settings.standalone.default_locale)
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
    .bind(&settings.region)
    .bind(&settings.tenant_databases.host)
    .bind(i32::from(settings.tenant_databases.port))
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
        .connect(&settings.tenant_databases.admin_url)
        .await
        .context("connecting to Postgres admin database")?;
    ensure_role(&admin, &db_ident, &db_password)
        .await
        .context("creating standalone tenant database role")?;
    ensure_database(&admin, &db_ident, &db_ident)
        .await
        .context("creating standalone tenant database")?;
    admin.close().await;

    let tenant_pool = mlms_db::connect_tenant_lazy(
        &TenantConnection {
            host: &settings.tenant_databases.host,
            port: settings.tenant_databases.port,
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
            .context("migrating standalone tenant database")?;

        let s3 = mlms_storage::client(&settings.object_storage);
        if let Err(err) = mlms_storage::ensure_bucket(&s3, &bucket).await {
            tracing::warn!(%bucket, error = %err, "ensuring standalone bucket failed; continuing");
        }

        let mut ttx = tenant_pool.begin().await?;
        let user_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (id, email, display_name, password_hash) VALUES ($1, $2, $3, $4) \
             ON CONFLICT ((lower(email))) DO UPDATE SET updated_at = users.updated_at \
             RETURNING id",
        )
        .bind(new_id())
        .bind(owner_email.to_ascii_lowercase())
        .bind(owner_name)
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

    tracing::info!(%tenant_id, %slug, %owner_email, "standalone organisation initialized");
    Ok(())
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

fn derive_slug(explicit: Option<&str>, org_name: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bootstrap_standalone_command() {
        assert_eq!(
            parse_args(["bootstrap-standalone".to_owned()]).expect("parse"),
            Some(Command::BootstrapStandalone)
        );
    }

    fn tenant() -> TenantDatabase {
        TenantDatabase {
            tenant_id: Uuid::now_v7(),
            database_host: "localhost".into(),
            database_port: 5432,
            database_name: "t".into(),
            database_role: "t".into(),
            database_password_sealed: "sealed".into(),
        }
    }

    fn tenants(n: usize) -> Vec<TenantDatabase> {
        (0..n).map(|_| tenant()).collect()
    }

    #[test]
    fn canary_is_clamped_to_the_tenant_count() {
        let tenants = tenants(3);
        let (canary, batches) = plan_rollout(&tenants, 10, 50);
        assert_eq!(canary.len(), 3);
        assert!(batches.is_empty());
    }

    #[test]
    fn zero_canary_skips_the_gate_and_batches_from_the_start() {
        let tenants = tenants(5);
        let (canary, batches) = plan_rollout(&tenants, 0, 2);
        assert!(canary.is_empty());
        assert_eq!(
            batches.iter().map(|b| b.len()).collect::<Vec<_>>(),
            [2, 2, 1]
        );
    }

    #[test]
    fn remaining_tenants_are_chunked_after_the_canary() {
        let tenants = tenants(12);
        let (canary, batches) = plan_rollout(&tenants, 2, 5);
        assert_eq!(canary.len(), 2);
        assert_eq!(batches.iter().map(|b| b.len()).collect::<Vec<_>>(), [5, 5]);
        let total: usize = batches.iter().map(|b| b.len()).sum();
        assert_eq!(canary.len() + total, 12);
    }

    #[test]
    fn zero_batch_size_never_stalls() {
        let tenants = tenants(3);
        let (_, batches) = plan_rollout(&tenants, 0, 0);
        assert_eq!(batches.len(), 3, "treated as batches of 1");
    }

    fn parse(args: &[&str]) -> anyhow::Result<Option<Command>> {
        parse_args(args.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn parses_commands_and_flags() {
        assert_eq!(parse(&["control"]).expect("parses"), Some(Command::Control));
        assert_eq!(
            parse(&["tenants"]).expect("parses"),
            Some(Command::Tenants {
                canary: DEFAULT_CANARY,
                batch_size: DEFAULT_BATCH_SIZE
            })
        );
        assert_eq!(
            parse(&["tenants", "--canary", "0", "--batch-size=7"]).expect("parses"),
            Some(Command::Tenants {
                canary: 0,
                batch_size: 7
            })
        );
        assert_eq!(parse(&[]).expect("parses"), None);
        assert_eq!(parse(&["tenants", "--help"]).expect("parses"), None);
        assert!(parse(&["bogus"]).is_err());
        assert!(parse(&["control", "--canary", "1"]).is_err());
        assert!(parse(&["tenants", "--canary"]).is_err());
        assert!(parse(&["tenants", "--canary", "x"]).is_err());
    }

    #[test]
    fn empty_tenant_list_plans_nothing() {
        let (canary, batches) = plan_rollout(&[], 5, 50);
        assert!(canary.is_empty());
        assert!(batches.is_empty());
    }

    #[test]
    fn canary_tenants_are_excluded_from_the_batches() {
        let tenants = tenants(7);
        let (canary, batches) = plan_rollout(&tenants, 3, 100);
        let canary_ids: Vec<_> = canary.iter().map(|t| t.tenant_id).collect();
        for batch in &batches {
            for tenant in *batch {
                assert!(!canary_ids.contains(&tenant.tenant_id));
            }
        }
    }
}
