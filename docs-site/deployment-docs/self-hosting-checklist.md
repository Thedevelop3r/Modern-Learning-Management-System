---
sidebar_position: 9
title: Self-hosting checklist
---

# Self-hosting checklist

Everything here is enforced, not just recommended — a service **refuses to start** outside `MLMS_ENVIRONMENT=local` until these are addressed (see [Backend → Multi-tenancy & configuration](/backend/multi-tenancy-and-config#config-validation)).

## Before you set `MLMS_ENVIRONMENT` to anything but `local`

- [ ] Generate and set **three distinct** JWT secrets, each ≥32 random bytes: `MLMS_AUTH__JWT_SECRET`, `MLMS_PLATFORM_AUTH__JWT_SECRET`, `MLMS_LIVE__ROOM_TOKEN_SECRET`. None may equal another, and none may be the dev-default.
- [ ] Generate `MLMS_SECRETS__ENCRYPTION_KEY` — exactly 64 hex characters (32 random bytes).
- [ ] Generate `MLMS_LIVE__TURN_SECRET` and configure coturn with the matching `static-auth-secret`.
- [ ] Generate `MLMS_DOMAINS__INTERNAL_TOKEN` — at least 16 bytes, and firewall `/internal/*` so only your own edge proxy can reach it regardless (see [Custom domains](./custom-domains)).
- [ ] Set `MLMS_HTTP__PERMISSIVE_CORS=false` (or just leave it unset — this is the non-local default).
- [ ] Set `MLMS_AUTH__REQUIRE_ADMIN_TWO_FACTOR=true` (again, the non-local default — but verify it explicitly).
- [ ] Point `MLMS_CONTROL_DATABASE__URL` and the tenant-database settings at real, backed-up Postgres — not the dev compose stack.
- [ ] Decide your object storage provider (`MLMS_OBJECT_STORAGE__*`) and, if you want per-tenant KMS encryption, configure `KMS__*` too.

## Secrets management

Generate and store the values above in whatever secret manager your platform uses — environment injection at deploy time, not baked into an image or committed anywhere. Treat `MLMS_TENANT_DATABASES__ADMIN_URL` (the provisioner's privileged database connection) with the same care as a root database credential — it can create and own arbitrary databases on the cluster.

## Optional integrations — decide what you actually need live

Each of these degrades gracefully if left unconfigured (see [Backend → Crates](/backend/crates#integration-scaffolds-used-but-never-live-tested)), so you can ship without them and add them later:

- [ ] **Amazon SES** (`MLMS_MAIL__SES__*`) — without it, custom-sending-domain DKIM falls back to a non-functional scaffold. Transactional email itself still works over plain SMTP regardless.
- [ ] **FCM / APNs** (`MLMS_PUSH__*`) — without either, push notifications are logged instead of delivered; in-app notifications still work.
- [ ] **AWS KMS** (`MLMS_OBJECT_STORAGE__KMS__*`) — without it, tenant buckets keep your storage backend's own default encryption rather than a per-tenant key.
- [ ] **ffmpeg** (`MLMS_TRANSCODE__FFMPEG_PATH`) — without it, uploaded video lessons fail transcoding with a clear error instead of silently hanging; everything else about the lesson still works, just without an HLS stream.

None of these integrations have been exercised against a real provider account anywhere this project has run — budget time to validate each one in a staging environment before depending on it in production.

## Infrastructure

- [ ] Postgres with continuous WAL archiving and a tested restore procedure — see [Architecture → Backups & disaster recovery](/architecture/security-and-data#backups--disaster-recovery-as-designed) for the design target.
- [ ] PgBouncer in front of Postgres if you expect many tenant databases — see [Local development stack](./local-dev-stack#why-pgbouncer-is-configured-the-way-it-is) for why its config uses a wildcard database entry.
- [ ] Redis/Valkey reachable from every API replica, so rate limiting is actually shared rather than silently per-process.
- [ ] NATS reachable from every service, so tenant-status and domain-change cache invalidation is prompt rather than falling back to TTL expiry everywhere.
- [ ] An edge/ingress that terminates TLS, forwards the real client IP (configure `MLMS_HTTP__TRUSTED_PROXY_HOPS` to match), and — if you support custom domains — calls `/internal/domains/allowed` before issuing a certificate.
- [ ] coturn (or an equivalent TURN server) reachable by clients behind restrictive school/corporate firewalls.

## First run

1. `migrator control`
2. Start `platform-api` with `MLMS_PLATFORM_AUTH__BOOTSTRAP_EMAIL`/`BOOTSTRAP_PASSWORD` set, to create your first platform staff account.
3. Start `provisioner`, `lms-api`, `media-sfu`, `workers`.
4. Sign up a test organisation end-to-end and confirm provisioning succeeds — see the repository's development guide (`docs/development.md`, "Create an organisation with the API") for the exact curl sequence.
5. Sign in to the [platform console](/enterprise/platform-console) with your bootstrap account and confirm the test organisation shows up `active`.
