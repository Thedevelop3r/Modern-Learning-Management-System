//! Migrations dashboard (PLAN.md §6's own "migrations dashboard"):
//! whether the control database and every tenant database have every
//! migration `migrator` (this workspace's own migration-runner binary)
//! knows about applied, without having to read its logs.
//!
//! This used to open a fresh connection to every
//! active/suspended tenant's own database on every request (the same
//! one-connection-per-tenant approach `organizations.rs`'s own
//! `organization_usage` still uses) -- fine for the handful of tenants a
//! test or early deployment has, but not something a fleet of thousands
//! would want polled on every dashboard load. `bins/workers` now rechecks
//! each tenant on its own schedule (`JobsSettings.migration_check_interval_secs`)
//! and writes the result to `tenant_migration_status`; this handler just
//! reads that cached table (control-database only, no tenant connections at
//! request time). It also now distinguishes the two ways a tenant can be
//! missing real data: `tenants_not_provisioned` (no row at all -- no
//! `tenant_resources` yet, so `bins/workers` has never even attempted a
//! check) versus `tenants_unreachable` (a row exists, but its most recent
//! check failed to reach the database) -- the original version conflated
//! both into a silent skip.

use axum::Json;
use axum::extract::State;
use mlms_db::CONTROL_MIGRATOR;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::staff_auth::PlatformAccess;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(migrations_status))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PendingMigration {
    pub version: i64,
    pub description: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DatabaseMigrationStatus {
    pub applied_count: usize,
    pub known_count: usize,
    pub pending: Vec<PendingMigration>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TenantBehind {
    pub organization_id: Uuid,
    pub name: String,
    pub pending_count: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MigrationsDashboard {
    pub control: DatabaseMigrationStatus,
    /// Active or suspended tenants missing at least one migration
    /// `migrator tenants` would apply, per each one's own most recent
    /// *successful* check -- which may predate a tenant's current
    /// `reachable = false` state (see `bins/workers`' own upsert: a failed
    /// check never overwrites the last known-good `pending` list). Still
    /// showing last-known data here beats silently hiding a real problem
    /// just because the tenant happens to be unreachable right now.
    pub tenants_behind: Vec<TenantBehind>,
    /// Active or suspended tenants whose most recent scheduled check
    /// succeeded.
    pub tenants_checked: usize,
    /// Active or suspended tenants with an allocated database whose most
    /// recent scheduled check couldn't reach it. Different from
    /// [`Self::tenants_not_provisioned`]: this tenant has resources, just
    /// not a reachable database right now.
    pub tenants_unreachable: usize,
    /// Active or suspended tenants with no allocated database at all yet
    /// (no `tenant_resources` row) -- provisioning hasn't finished, or
    /// failed before getting that far. `bins/workers` has never attempted a
    /// check for these, so they have no row in `tenant_migration_status`.
    pub tenants_not_provisioned: usize,
    /// RFC 3339 timestamp of the least-recently-checked tenant among
    /// `tenants_checked`/`tenants_unreachable` -- `None` if neither has any
    /// members yet. A console can use this to warn when the cache looks
    /// stale (`bins/workers` isn't running, say).
    pub oldest_check: Option<String>,
}

async fn applied_versions(pool: &sqlx::PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success ORDER BY version")
        .fetch_all(pool)
        .await
        .unwrap_or_default()
}

/// Control-database migration status, plus a summary of which tenant
/// databases are behind.
#[utoipa::path(
    get,
    path = "/v1/platform/migrations",
    tag = "platform",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Migration status", body = MigrationsDashboard),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails)
    )
)]
async fn migrations_status(
    State(state): State<AppState>,
    _access: PlatformAccess,
) -> Result<Json<MigrationsDashboard>, ApiError> {
    let control_applied = applied_versions(&state.pool).await;
    let control_pending: Vec<PendingMigration> = CONTROL_MIGRATOR
        .migrations
        .iter()
        .filter(|m| !control_applied.contains(&m.version))
        .map(|m| PendingMigration {
            version: m.version,
            description: m.description.to_string(),
        })
        .collect();
    let control = DatabaseMigrationStatus {
        applied_count: control_applied.len(),
        known_count: CONTROL_MIGRATOR.migrations.len(),
        pending: control_pending,
    };

    let total_tenants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM organizations WHERE status IN ('active', 'suspended')",
    )
    .fetch_one(&state.pool)
    .await?;

    #[derive(sqlx::FromRow)]
    struct StatusRow {
        organization_id: Uuid,
        name: String,
        reachable: bool,
        /// Array of `{"version": ..., "description": ...}`; `None` only if
        /// no check has ever succeeded for this tenant.
        pending: Option<serde_json::Value>,
        checked_at: String,
    }
    let rows: Vec<StatusRow> = sqlx::query_as(
        "SELECT s.organization_id, o.name, s.reachable, s.pending, \
                to_json(s.checked_at) #>> '{}' AS checked_at \
         FROM tenant_migration_status s JOIN organizations o ON o.id = s.organization_id \
         WHERE o.status IN ('active', 'suspended')",
    )
    .fetch_all(&state.pool)
    .await?;

    let mut tenants_behind = Vec::new();
    let mut tenants_checked = 0usize;
    let mut tenants_unreachable = 0usize;
    for row in &rows {
        if row.reachable {
            tenants_checked += 1;
        } else {
            tenants_unreachable += 1;
        }
        let pending_count = row
            .pending
            .as_ref()
            .and_then(|p| p.as_array())
            .map_or(0, Vec::len);
        if pending_count > 0 {
            tenants_behind.push(TenantBehind {
                organization_id: row.organization_id,
                name: row.name.clone(),
                pending_count,
            });
        }
    }
    let tenants_not_provisioned = (total_tenants as usize).saturating_sub(rows.len());
    let oldest_check = rows.iter().map(|row| row.checked_at.clone()).min();

    Ok(Json(MigrationsDashboard {
        control,
        tenants_behind,
        tenants_checked,
        tenants_unreachable,
        tenants_not_provisioned,
        oldest_check,
    }))
}
