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
use mlms_db::{CONTROL_MIGRATOR, TENANT_MIGRATOR, TenantConnection};
use mlms_secrets::SecretBox;
use sqlx::PgPool;
use uuid::Uuid;

const SERVICE: &str = "migrator";
const DEFAULT_CANARY: usize = 5;
const DEFAULT_BATCH_SIZE: usize = 50;

const USAGE: &str = "Applies control and tenant database migrations

Usage:
  migrator control
      Migrates the global control database.
  migrator tenants [--canary N] [--batch-size N]
      Migrates every active or suspended tenant database.
      --canary N      Oldest tenants migrated first; the rollout stops here
                      if any fail. 0 skips the gate (default 5).
      --batch-size N  Remaining tenants migrated in groups of this size, for
                      progress logging (default 50).";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Control,
    Tenants { canary: usize, batch_size: usize },
}

/// Parses `control` or `tenants [--canary N] [--batch-size N]` (also
/// `--canary=N`). `Ok(None)` means help was asked for.
fn parse_args(args: impl IntoIterator<Item = String>) -> anyhow::Result<Option<Command>> {
    let mut args = args.into_iter();
    let command = match args.next().as_deref() {
        None | Some("-h" | "--help" | "help") => return Ok(None),
        Some("control") => Command::Control,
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

#[cfg(test)]
mod tests {
    use super::*;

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
