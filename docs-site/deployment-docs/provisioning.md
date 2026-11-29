---
sidebar_position: 4
title: Provisioning
---

# Provisioning

The `provisioner` service turns a verified signup into a working tenant. It runs no HTTP server — it's a polling worker, claiming jobs from the control database's `provisioning_jobs` table with `FOR UPDATE SKIP LOCKED` (so you can safely run more than one instance for redundancy), polling once a second.

## What happens for a new organisation

Every step is **idempotent** — if the provisioner crashes mid-job, or a step is retried, it simply re-runs from wherever it left off rather than duplicating work:

1. **Resource record** — a `tenant_resources` row is created (or reused, on retry): region, DB host/port, a generated database name (`tenant_{uuid}`), a role of the same name, a freshly generated 40-character password (sealed with `mlms_secrets` before it's written anywhere), and a bucket name.
2. **Role and database** — `CREATE ROLE`/`ALTER ROLE ... WITH LOGIN PASSWORD ...` on the shared tenant Postgres cluster (using the admin connection from `MLMS_TENANT_DATABASES__ADMIN_URL`), then `CREATE DATABASE ... OWNER ...` and `REVOKE ALL ON DATABASE ... FROM PUBLIC`.
3. **Tenant migrations** run against the new database (the same `TENANT_MIGRATOR` the `migrator` CLI uses).
4. **Storage bucket** is created (`mlms_storage::ensure_bucket`); if KMS is configured (see [Configuration reference](./configuration)), a per-tenant encryption key is created or reused and set as the bucket's default encryption.
5. **Admin account** is seeded from the signup payload (display name, email, password) with an `owner` role grant — also idempotent (`ON CONFLICT ... DO UPDATE`).
6. On success: the job is marked `succeeded` and the organisation `active`. On failure: exponential backoff (`2^attempts` seconds, capped at 300s) up to 5 attempts, after which both the job and the organisation are marked `failed` with the error recorded — visible in the [platform console](/enterprise/platform-console).

## The maintenance sweep

Every 10 minutes, the provisioner also:

- **Purges expired signups** — an organisation still `pending_verification` whose verification link has expired (24 hours) is deleted, freeing the email address for a retry.
- **Re-checks custom domains** — up to 200 due domains (oldest-checked first) get a fresh DNS lookup against their verification token:
  - Success: status returns to `active`, failure count resets. If it had been `misconfigured`, it's restored to being served again.
  - Failure: failure count increments; once it reaches the configured maximum (default 3), the domain flips to `misconfigured` and stops being served, and a NATS event tells every `lms-api` process to drop it from their cache immediately rather than waiting out the TTL.

This is what makes "an admin's DNS briefly breaks, then gets fixed" self-healing, and "an admin's DNS breaks and stays broken" fail safe (stop serving it) rather than silently serving an orphaned hostname forever.

## Operating the provisioner

- Run more than one instance for availability — the `FOR UPDATE SKIP LOCKED` claim means they won't double-process a job.
- Watch its logs/error field on failed `provisioning_jobs` rows if an organisation gets stuck in `provisioning` — the platform console surfaces the 10 most recent provisioning attempts and their errors per organisation.
- The admin database connection it uses (`tenant_databases.admin_url`) needs `CREATEDB`/`CREATEROLE` — scope it narrowly to the tenant Postgres cluster, not the control database.
