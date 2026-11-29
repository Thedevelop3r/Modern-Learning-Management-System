-- Cached, scheduled tenant migration status (Item 8's own follow-up to
-- Phase O's migrations dashboard): `bins/workers` periodically rechecks
-- each active/suspended tenant's own database
-- (`JobsSettings.migration_check_interval_secs`) and writes the result
-- here, instead of `platform-api::migrations.rs` opening a fresh
-- connection to every tenant database on every dashboard request.
--
-- No row at all for an organisation means it has never been provisioned
-- (no `tenant_resources` row yet -- `TenantRegistry::pool` fails for
-- exactly that reason, and the worker never writes a row in that case).
-- `reachable = false` means the opposite: a database that *is* allocated,
-- but couldn't actually be reached or queried on the most recent attempt.
-- `pending` (and `checked_at`) are only ever overwritten by a *successful*
-- check, so a transient failure never erases the last known-good result --
-- see `bins/workers`' own upsert.

CREATE TABLE tenant_migration_status (
    organization_id  uuid PRIMARY KEY REFERENCES organizations(id) ON DELETE CASCADE,
    reachable        boolean NOT NULL,
    -- Array of {"version": ..., "description": ...} for every migration
    -- `TENANT_MIGRATOR` knows about that this tenant's database hasn't
    -- applied. NULL only if no check has ever succeeded.
    pending          jsonb,
    checked_at       timestamptz NOT NULL DEFAULT now()
);
