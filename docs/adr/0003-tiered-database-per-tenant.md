# 0003. A database and bucket per tenant

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §5

## Context

Each organisation (school, college, university) must be strictly isolated. The original brief asked for a dedicated server, database and S3 bucket per organisation. The platform must scale to thousands of tenants, many of them small and mostly idle, without becoming expensive to run.

## Decision

- **Every tenant** gets its **own PostgreSQL database** and its **own object-storage bucket** (encrypted with a per-tenant key), plus a per-tenant Redis/Valkey ACL user restricted to a key prefix.
- **Application services are shared:** stateless, tenant-aware services serve every tenant. Tenant databases are hosted densely on shared Postgres servers behind PgBouncer.
- A global **control database** stores organisations, tenant resources and domains; it holds no student data.
- Requests are resolved to a tenant by host (platform subdomain or verified custom domain); tokens carry a tenant id that must match.
- Tenant resources are created by an idempotent **provisioner**; schema migrations roll out across tenant databases in canary batches.
- Postgres Row-Level Security is used *inside* a tenant database for campus/department scoping, not as the tenant boundary.

## Alternatives considered

- **Dedicated server for every tenant** — maximum isolation but prohibitive cost and operational load for thousands of small schools.
- **Shared database with `tenant_id` + RLS** — cheapest, but one missed filter leaks data across institutions, and per-tenant backup, restore, export and deletion become hard.
- **Schema per tenant** — better than shared tables but still one failure/backup domain and awkward per-tenant restores.

## Consequences

- Strong isolation; per-tenant export, deletion and restore are straightforward.
- Moving a large tenant to its own database server is a data move, not a re-architecture.
- We must build and operate tooling for many databases: connection pool management, migration orchestration, schema-version gating, and monitoring per tenant.
