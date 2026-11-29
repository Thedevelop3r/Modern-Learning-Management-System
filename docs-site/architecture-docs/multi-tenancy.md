---
sidebar_position: 2
title: Multi-tenancy model
---

# Multi-tenancy model

## The core decision: database + bucket per tenant

Every organisation gets its **own PostgreSQL database**, its **own object-storage bucket** (encrypted, with an optional per-tenant KMS key), and a per-tenant Redis/Valkey ACL user restricted to a key prefix. A single global **control database** holds only platform-wide state — organisations, tenant resource records, domains, platform staff — and no student data at all.

This was chosen over the cheaper, more common alternative of one shared database with a `tenant_id` column and row-level security, for reasons spelled out in [ADR 0003](./decisions):

> "A single missed `tenant_id` filter or RLS policy bug leaks data across institutions... Database-per-tenant... makes GDPR-style 'export/delete everything for this school' trivial."

The trade-off is operational: the platform has to manage connection pooling, migration orchestration, and per-tenant monitoring across potentially thousands of databases, rather than one. [PgBouncer](/deployment/local-dev-stack) and the [canary-batch migration strategy](/backend/migrations) exist specifically to make that manageable.

## Compute isolation is a deployment choice

Data isolation (a separate database and a separate bucket) is the same for
every organisation. **Compute isolation** is a choice the operator makes per
organisation: whether it shares application pods and a database cluster
with others, or gets its own. Modern LMS is free, so this is about size and
regulatory needs, not a paid tier.

| Option | Compute | Database | Object storage | Redis |
|---|---|---|---|---|
| Shared (default) | Shared, stateless pods | Dedicated DB on a shared, pooled cluster | Dedicated bucket, optional per-tenant KMS key | Shared cluster, per-tenant ACL and key prefix |
| Dedicated | Its own Kubernetes namespace or cluster, optionally in its own region | Dedicated Postgres cluster | Dedicated bucket, optional customer-managed key (BYOK) | Dedicated Redis |

Because every tenant already has its own database and bucket, **moving an
organisation from shared to dedicated is a data move** (logical replication
plus cutover), not a re-architecture.

## Provisioning a new organisation

The `provisioner` service (see [Backend → Services](/backend/services#provisioner--tenant-allocation)) claims jobs from the control database's `provisioning_jobs` table and runs, idempotently, for each new signup:

1. **Record the resource allocation** — a `tenant_resources` row: region, DB host/port, DB name (`tenant_{uuid}`), DB role, a freshly generated and sealed password, bucket name.
2. **Create the role and database** on the shared tenant Postgres cluster — `CREATE ROLE`, `CREATE DATABASE ... OWNER ...`, then `REVOKE ALL ... FROM PUBLIC`.
3. **Run tenant migrations** against the new database.
4. **Create the storage bucket**, and — if AWS KMS is configured — a per-tenant encryption key, set as the bucket's default SSE-KMS key.
5. **Seed the admin account** from the signup payload.
6. Mark the job and the organisation `active`. A failure retries with exponential backoff up to 5 attempts before both are marked `failed` with the error recorded.

Every step is written to tolerate being re-run from scratch — a crashed provisioner simply picks the job back up.

A background maintenance sweep (every 10 minutes) also purges signups that were never verified within 24 hours, and re-checks custom domains that are due for re-verification (see [Enterprise → Custom domains](/enterprise/domains-and-email)).

## Tenant resolution

Every tenant-facing request is classified by its `Host` header: either a platform subdomain (`{slug}.modernlms.app`) or a verified custom domain, looked up against the control database. A `TenantRegistry` caches this resolution with a TTL; **NATS** pub/sub lets services react to a status or domain change immediately rather than waiting out that TTL — explicitly best-effort, never load-bearing for correctness (see [ADR 0005](./decisions)).

Full mechanics: [Backend → Multi-tenancy & configuration](/backend/multi-tenancy-and-config#tenant-resolution-by-host).

## Row-level security's actual role

Postgres row-level security *is* used in this system — just not as the tenant boundary. Inside one tenant's own database, RLS scopes data to a campus/department/program/course/section the way [RBAC scopes](/backend/auth-and-rbac#rbac-model) do at the application layer. The tenant boundary itself is a different database connection entirely, which is a stronger guarantee than any policy running inside a shared one.
