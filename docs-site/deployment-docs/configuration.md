---
sidebar_position: 3
title: Configuration reference
---

# Configuration reference

Every setting is an environment variable prefixed `MLMS_`, with **double underscore** separating nested fields: `MLMS_HTTP__PORT=9000`, `MLMS_LIVE__SFU__ANNOUNCE_IP=203.0.113.7`. Defaults target the local Docker Compose stack. See [Backend → Multi-tenancy & configuration](/backend/multi-tenancy-and-config) for how the loader itself works and what it validates.

## Core

| Variable | Meaning |
|---|---|
| `MLMS_ENVIRONMENT` | `local` \| `dev` \| `staging` \| `production`. Anything but `local` enables JSON logs and the hardening checks below. |
| `MLMS_REGION` | Region identifier recorded on every tenant this deployment provisions. |
| `MLMS_PLATFORM_DOMAIN` | The apex domain tenant subdomains live under, e.g. `modernlms.app`. |
| `MLMS_LOG` | `tracing`/`RUST_LOG`-style filter, e.g. `debug,sqlx=warn`. Default `info`. |

## HTTP (`MLMS_HTTP__*`)

| Variable | Meaning |
|---|---|
| `HOST`, `PORT` | Bind address. |
| `REQUEST_TIMEOUT_SECS` | Per-request timeout. |
| `PERMISSIVE_CORS` | Dev-only CORS for a frontend dev server on a different origin; **must be `false` outside `local`**. |
| `TRUSTED_PROXY_HOPS` | Number of reverse-proxy hops that append to `X-Forwarded-For`, so client-IP rate limiting reads the real client. |

## Databases

| Variable | Meaning |
|---|---|
| `MLMS_CONTROL_DATABASE__URL`, `__MAX_CONNECTIONS`, `__ACQUIRE_TIMEOUT_SECS` | The control database. |
| `MLMS_TENANT_DATABASES__HOST`, `__PORT`, `__ADMIN_URL`, `__MAX_CONNECTIONS_PER_TENANT`, `__POOL_IDLE_SECS` | The shared tenant-database cluster; `ADMIN_URL` is a privileged `CREATEDB`/`CREATEROLE` connection, used only by the provisioner. |

## Object storage (`MLMS_OBJECT_STORAGE__*`)

| Variable | Meaning |
|---|---|
| `ENDPOINT` | S3-compatible endpoint; unset = real AWS S3. |
| `REGION`, `ACCESS_KEY_ID`, `SECRET_ACCESS_KEY` | Credentials. |
| `BUCKET_PREFIX` | Tenant buckets are named `{bucket_prefix}-{tenant uuid}`. |
| `KMS__ACCESS_KEY_ID`, `KMS__SECRET_ACCESS_KEY`, `KMS__REGION` | Optional — enables a real per-tenant AWS KMS encryption key for each tenant's bucket. All three unset = buckets keep the storage backend's own default encryption. |

## Secrets & auth

| Variable | Meaning |
|---|---|
| `MLMS_SECRETS__ENCRYPTION_KEY` | 64 hex characters (32 bytes) — seals tenant DB passwords at rest. |
| `MLMS_AUTH__JWT_SECRET` | ≥32 bytes — tenant access/refresh tokens. |
| `MLMS_AUTH__ACCESS_TOKEN_TTL_SECS`, `__REFRESH_TOKEN_TTL_SECS` | Token lifetimes. |
| `MLMS_AUTH__REQUIRE_ADMIN_TWO_FACTOR` | **Must be `true`** outside `local`. |
| `MLMS_PLATFORM_AUTH__JWT_SECRET` | ≥32 bytes, must differ from both the tenant and live-room secrets — platform staff tokens. |
| `MLMS_PLATFORM_AUTH__ACCESS_TOKEN_TTL_SECS`, `__REFRESH_TOKEN_TTL_SECS` | Platform-staff token lifetimes. |
| `MLMS_PLATFORM_AUTH__BOOTSTRAP_EMAIL`, `__BOOTSTRAP_PASSWORD` | Creates the first platform staff account at startup if none exists yet; safe to leave set afterwards (never overwrites an existing account). |

## Live classes (`MLMS_LIVE__*`)

| Variable | Meaning |
|---|---|
| `ROOM_TOKEN_SECRET` | ≥32 bytes, must differ from the other two JWT secrets — short-lived room-join tokens. |
| `ROOM_TOKEN_TTL_SECS` | Token lifetime. |
| `SIGNALLING_URL` | What the client is told to connect to. |
| `STUN_URLS`, `TURN_URLS`, `TURN_SECRET`, `TURN_CREDENTIAL_TTL_SECS` | ICE server config; `TURN_SECRET` must match coturn's `static-auth-secret`. |

### SFU tuning (`MLMS_LIVE__SFU__*`)

See [Scaling the SFU](./scaling-the-sfu) for how to use these; listed here for reference:

`UDP_BIND`, `ANNOUNCE_IP`, `MAX_PARTICIPANTS_PER_ROOM`, `UDP_BUFFER_BYTES`, `SEND_BATCH`, `ENGINE_THREADS`, `ROOM_SPILL_AFTER`, `RTP_FORWARDING`, `TOP_N_AUDIO`, `LAST_N_VIDEO`.

## Mail (`MLMS_MAIL__*`)

| Variable | Meaning |
|---|---|
| `SMTP_URL`, `FROM` | Outgoing mail relay (Mailpit locally). |
| `SES__ACCESS_KEY_ID`, `SES__SECRET_ACCESS_KEY`, `SES__REGION` | Optional — enables real Amazon SES domain-identity creation (Easy DKIM) for [custom sending domains](/enterprise/domains-and-email). Without these, sending-domain DKIM falls back to a non-functional scaffold TXT record. |

## Push (`MLMS_PUSH__*`)

| Variable | Meaning |
|---|---|
| `FCM_PROJECT_ID`, `FCM_CLIENT_EMAIL`, `FCM_PRIVATE_KEY` | A Firebase service account — Android/web push. |
| `APNS_TEAM_ID`, `APNS_KEY_ID`, `APNS_PRIVATE_KEY`, `APNS_TOPIC`, `APNS_SANDBOX` | A `.p8` APNs auth key — iOS push. `APNS_SANDBOX=true` for TestFlight/development builds. |

Either, both, or neither provider can be configured; an unconfigured platform's pushes are logged instead of delivered.

## Jobs, signup, rate limits, domains

| Variable | Meaning |
|---|---|
| `MLMS_JOBS__ASSIGNMENT_REMINDER_LEAD_SECS`, `__CLASS_REMINDER_LEAD_SECS`, `__MEETING_REMINDER_LEAD_SECS`, `__MIGRATION_CHECK_INTERVAL_SECS` | Background-job timing for `workers`. |
| `MLMS_SIGNUP__VERIFY_URL`, `__VERIFICATION_TTL_SECS`, `__RESEND_INTERVAL_SECS`, `__MAX_SENDS` | Organisation signup verification. |
| `MLMS_RATE_LIMITS__LOGIN_PER_MINUTE`, `__REFRESH_PER_MINUTE`, `__SIGNUP_PER_HOUR`, `__APPLICATIONS_PER_HOUR`, `__LOCKOUT_THRESHOLD`, `__LOCKOUT_BASE_SECS`, `__LOCKOUT_MAX_SECS`, `__LOCKOUT_WINDOW_SECS` | Per-IP limits and the per-login-name lockout. |
| `MLMS_DOMAINS__CNAME_TARGET`, `__MAX_PER_ORGANIZATION`, `__RECHECK_INTERVAL_SECS`, `__MAX_FAILED_CHECKS`, `__INTERNAL_TOKEN` | Custom-domain verification; see [Custom domains](./custom-domains). `INTERNAL_TOKEN` must be ≥16 bytes. |

## NATS, Redis, transcode

| Variable | Meaning |
|---|---|
| `MLMS_NATS__URL` | Best-effort event bus — every consumer degrades gracefully if unreachable. |
| `MLMS_REDIS__URL` | Shared store for per-IP rate limiting across replicas; falls back to per-process limiting if unreachable. |
| `MLMS_TRANSCODE__FFMPEG_PATH` | Optional path to an `ffmpeg` binary. Unset = video-transcode jobs fail immediately with a clear "not configured" reason instead of hanging. |

## What happens if you get a secret wrong

Outside `local`, `Settings::load` calls `validate()`, which **refuses to start the process** rather than running insecurely, if:

- Any JWT secret (tenant, platform-staff, live-room) is a dev-default value, shorter than 32 bytes, or equal to one of the other two.
- `secrets.encryption_key` isn't exactly 64 hex characters.
- `domains.internal_token` is a dev-default value or shorter than 16 bytes.
- `live.turn_secret` is still the dev-default.
- `http.permissive_cors` is `true`.
- `auth.require_admin_two_factor` is `false`.

If a service won't start in staging/production, check this list first.
