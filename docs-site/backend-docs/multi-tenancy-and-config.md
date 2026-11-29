---
sidebar_position: 5
title: Multi-tenancy & configuration
---

# Multi-tenancy & configuration

## Tenant resolution by host

Every tenant-facing request is classified by its `Host` header, via `mlms_tenancy::classify_host(host, platform_domain)`:

- `{slug}.{platform_domain}` (e.g. `hps.modernlms.app`) → `TenantHost::Platform { slug }`, provided the slug passes validation.
- Any other syntactically valid hostname → `TenantHost::Custom { hostname }`, looked up against the control database's verified `domains` table (ownership proven earlier via a DNS TXT record — see `mlms_domains`).
- Returns `None` for the bare platform apex, `www`, a reserved-word list (`admin`, `api`, `app`, `assets`, `auth`, `billing`, `cdn`, `custom`, `docs`, `help`, `mail`, `media`, `platform`, `sfu`, `static`, `status`, `support`, `turn`, `ws`, `www`), and invalid or IP-literal hosts.

Slug rules: a single DNS label, 3–63 characters, lowercase letters/digits/hyphens, no leading/trailing hyphen, not a reserved word.

`TenantRegistry` resolves a classified host to a `TenantRecord` against the control database, **caching with a TTL**, and hands out a lazily-connecting per-tenant `PgPool` sized small (a service may hold a pool per tenant it's recently served). `TenantEvents` (NATS pub/sub) lets services react to a status/domain change immediately instead of waiting out the cache TTL — explicitly best-effort: every consumer still works correctly, just less promptly, if NATS is unreachable.

## The two-database model

- **Control database** — one global Postgres database: the organisation/tenant registry, platform staff accounts, signup/verification, mail-domain (SES) records, custom-domain verification state, provisioning jobs, tenant migration-status cache, sealed tenant DB credentials. 17 migrations (the latest drops the old billing tables), embedded via `CONTROL_MIGRATOR`.
- **Tenant databases** — one Postgres database *per organisation*, created by the provisioner on signup with its own role and (sealed) password. Holds everything specific to that school: users/roles/RBAC, academics, content, assignments/grading, attendance, finance, chat, live sessions, and so on. 56 migrations, embedded via `TENANT_MIGRATOR`, applied identically to every tenant database.

`lms-api` holds a pool to the control database (for control-side lookups such as custom domains) *and* resolves a separate tenant pool per request via `TenantRegistry`. `platform-api` only talks to the control database, except when impersonating a tenant user (it borrows `lms-api`'s own `TenantRegistry`/token keys) or running the migration-status dashboard (opens tenant pools transiently).

See [Architecture → Multi-tenancy model](/architecture/multi-tenancy) for *why* this shape was chosen over row-level security in a shared database.

## The `MLMS_` environment-variable system

Built on [`figment`](https://docs.rs/figment): a typed `Settings` struct has compiled-in defaults tuned for the local Docker Compose stack, overridden by environment variables prefixed `MLMS_`, with **double underscore** separating nested fields:

```
MLMS_HTTP__PORT=9000
MLMS_CONTROL_DATABASE__URL=postgres://...
MLMS_LIVE__SFU__ANNOUNCE_IP=203.0.113.7
```

Top-level sections: `environment`, `region`, `platform_domain`, `http`, `control_database`, `tenant_databases`, `object_storage` (+ nested `kms`), `secrets`, `auth`, `live` (+ nested `sfu`), `mail` (+ nested `ses`), `push`, `jobs`, `signup`, `rate_limits`, `domains`, `platform_auth`, `nats`, `redis`, `transcode`.

The full, authoritative list of env vars (including several not mentioned in the root README) is in [Deployment → Configuration reference](/deployment/configuration).

## Config validation

`Settings::load(default_port)` calls `validate()`, which **refuses to start** outside `Environment::Local` if:

- Any of the tenant JWT secret, platform-staff JWT secret, or live-room-token secret is a dev-default value, shorter than 32 bytes, or equal to either of the other two.
- `secrets.encryption_key` isn't exactly 64 hex characters.
- `domains.internal_token` is shorter than 16 bytes, or is the dev-default value.
- `live.turn_secret` is the dev-default value.
- `http.permissive_cors` is `true`.
- `auth.require_admin_two_factor` is `false`.

This is the mechanism that prevents the dev secrets baked into `Settings::defaults` from ever reaching a non-local deployment — if you've hit a "refuses to start" error in staging/production, it's almost always one of these.

## Connection helpers (`mlms_db`)

- `connect_lazy` — control DB; doesn't block startup if the database is briefly down, so `/health/ready` can correctly report "not ready" instead of the process failing to boot.
- `connect_tenant_lazy` — tenant DB; a small pool (`min_connections(0)`, short idle timeout), since a service may juggle many tenant pools concurrently.
