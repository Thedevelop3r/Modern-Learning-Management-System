---
sidebar_position: 3
title: Shared crates
---

# Shared crates

Nineteen library crates under `backend/crates/` provide everything the six services share. None of them run on their own.

| Crate | Package | Provides |
|---|---|---|
| `auth` | `mlms_auth` | Password hashing, tenant JWT access/refresh tokens, a **separate** token type/keys for platform staff, TOTP two-factor codes. |
| `config` | `mlms_config` | The typed `Settings` struct every service loads, via `figment`, from `MLMS_`-prefixed env vars. `Settings::validate()` refuses unsafe combinations outside `local`. |
| `core` | `mlms_core` | Minimal shared primitives: `TenantId`, `new_id()` (UUID generation). |
| `db` | `mlms_db` | PostgreSQL pool helpers (`connect_lazy`, `connect_tenant_lazy`, `ping`) and the two compile-time-embedded migrators, `CONTROL_MIGRATOR` and `TENANT_MIGRATOR`. |
| `domains` | `mlms_domains` | Custom-domain ownership verification — an org proves control of a hostname via a DNS TXT record at `_modernlms-verify.{hostname}`. |
| `fakemail` | `mlms_fakemail` | Development fake inboxes: made-up mailboxes, created at signup on request, whose mail is kept in the control database instead of leaving the platform (the web app's `/fake-email` page). Refused in production. |
| `http-common` | `mlms_http_common` | Shared HTTP building blocks every service uses: app assembly, `ApiError`/`ProblemDetails` (RFC 7807-style errors), liveness/readiness routes, rate limiting (`RedisStore`/`RateLimiter`), `serve`/`shutdown_signal`. |
| `idtemplate` | `mlms_idtemplate` | Parses and renders account ID/username/email templates, e.g. `{ORG}-{DEPT}-{YYYY}-{SEQ:4}` → `GHS-SCI-2026-0042`. Sequences are counted per rendered-pattern-minus-sequence, so e.g. a department+year combination restarts its counter each year. |
| `jobs` | `mlms_jobs` | A generic, per-database background job queue — enqueue, claim-with-lease (`FOR UPDATE SKIP LOCKED`), complete, retry-with-backoff, defer. Not tenant-aware itself; `workers` calls it once per tenant pool. |
| `live` | `mlms_live` | Live-class building blocks shared by `lms-api`, `media-sfu`, and load-test bots: a signalling protocol independent of the SFU implementation, short-lived room tokens, time-limited TURN credentials. |
| `lmsmail` | `mlms_lmsmail` | Organisations' own mailboxes at `{local}@{slug}.mail.{platform_domain}`: delivery into them and the message store behind lms-api's mail endpoints. |
| `mail` | `mlms_mail` | Outgoing email over SMTP (Mailpit locally, SES's SMTP interface or another relay elsewhere; tests use an in-memory outbox). A separate, optional `SesClient` creates a real SES domain identity with Easy DKIM for sending-domain verification — not used for actually sending mail. |
| `notify` | `mlms_notify` | Records an in-app notification and pushes to every device a recipient has registered, in one call. Recipients can opt out of email/push per notification kind; the in-app channel itself can never be turned off. |
| `push` | `mlms_push` | Outgoing push: FCM HTTP v1 (Android/web) and APNs HTTP/2 (iOS), independently configurable. Falls back to logging for any unconfigured platform. Token-signing is unit-tested against throwaway keys; no sandbox has had a real FCM/APNs credential, so live delivery has never been exercised. |
| `rbac` | `mlms_rbac` | Role-based access control — see [Auth & RBAC](./auth-and-rbac). |
| `secrets` | `mlms_secrets` | Seals secrets at rest (tenant DB passwords in the control database) with XChaCha20-Poly1305 under a platform key kept outside the database. |
| `storage` | `mlms_storage` | S3-compatible object storage client (AWS S3, Cloudflare R2, MinIO) plus a `KmsClient` for optional real per-tenant AWS KMS bucket-encryption keys. |
| `telemetry` | `mlms_telemetry` | Shared `tracing`/logging setup; log level via `MLMS_LOG` (an `RUST_LOG`-style filter). OpenTelemetry export is a stated future addition — today this is tracing/logging only, not metrics. |
| `tenancy` | `mlms_tenancy` | Tenant resolution by `Host` header, slug validation, the `TenantRegistry` (host → tenant, with caching), and `TenantEvents` (NATS pub/sub for cache invalidation). See [Multi-tenancy & configuration](./multi-tenancy-and-config). |

## Integration scaffolds, used but never live-tested

Several crates wrap a real third-party API but have not yet been tested against a real account — worth knowing before you debug one, so you don't assume a live round-trip has ever happened:

- `mail`'s `SesClient` (Amazon SES) — not yet tested with real AWS SES credentials.
- `push` (FCM/APNs) — not yet tested with real Firebase or Apple push credentials.
- `storage`'s `KmsClient` (AWS KMS) — not yet tested with real AWS KMS credentials.
- `transcode` (via `workers`, `ffmpeg`) — the transcode step itself is not covered by the automated tests, which run without `ffmpeg`.

Each of these is written as a genuine, hand-rolled REST client with real request-signing/verification logic (and that logic is unit-tested), gated behind config that, if absent, makes the feature degrade gracefully (logging instead of sending, a clear "unavailable" error instead of hanging) rather than crashing. Treat them as "correct once configured," not "battle-tested in production."
