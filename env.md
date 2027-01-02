# Environment variables

Every variable that can be set or changed to configure and run Modern LMS:
the Rust backend, the local Docker Compose stack, and the Next.js
frontend. Defaults shown are what each side falls back to when a variable
is unset — most of local development needs none of these, since the
defaults already target `infra/docker/compose.yaml`'s own stack (see the
root [README.md](README.md) for how to run things without setting any of
this by hand).

## Backend (`MLMS_*`)

The backend (`lms-api`, `platform-api`, `provisioner`, `workers`,
`media-sfu`, `migrator`) reads one typed `Settings` struct
(`backend/crates/config/src/lib.rs`), populated from `MLMS_`-prefixed
environment variables with `__` separating nested keys, e.g.
`MLMS_HTTP__PORT=9000`. Every default below is `Settings::defaults()`'s own
value, aimed at the local Docker Compose stack (`localhost` ports) — see
`infra/docker/compose.yaml`'s own `x-backend-env` anchor for the overrides
that point a *containerized* backend at the stack's service names instead.

Not every binary reads every setting below — `media-sfu`, for instance,
only reads `live.*`; an unused variable is simply ignored.

### Logging

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_LOG` | `info` | `tracing_subscriber::EnvFilter` spec, e.g. `debug,sqlx=warn`. Not `MLMS_`-prefixed-and-nested like the rest — read directly, not through `Settings`. |

### Core

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_ENVIRONMENT` | `local` | `local` \| `dev` \| `staging` \| `production`. Outside `local`, [`Settings::validate`](backend/crates/config/src/lib.rs) refuses to start with any development secret still in place (see **Production requirements** below). |
| `MLMS_REGION` | `eu-central` | Recorded against every tenant this deployment provisions. |
| `MLMS_PLATFORM_DOMAIN` | `modernlms.localhost` | Apex domain tenant subdomains hang off of. |

### Deployment & standalone mode (`MLMS_DEPLOYMENT__*`, `MLMS_STANDALONE__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_DEPLOYMENT__MODE` | `multi_tenant` | `multi_tenant` (managed via `platform-api` + `provisioner`) or `standalone` (single self-hosted organisation; resolves any `Host` directly to that organisation). |
| `MLMS_STANDALONE__ORG_NAME` | unset | Organisation display name used by `migrator bootstrap-standalone` (defaults to `My Institution`). |
| `MLMS_STANDALONE__ORG_SLUG` | unset | Optional slug for the standalone organisation (derived from `ORG_NAME` if unset). |
| `MLMS_STANDALONE__ORG_KIND` | `school` | `school` \| `college` \| `university`. |
| `MLMS_STANDALONE__COUNTRY_CODE` | `US` | Two-letter ISO 3166-1 country code. |
| `MLMS_STANDALONE__TIMEZONE` | `UTC` | IANA timezone for the standalone organisation. |
| `MLMS_STANDALONE__DEFAULT_LOCALE` | `en` | Default locale (`en`, `ar`, `ur`). |
| `MLMS_STANDALONE__OWNER_NAME` | unset | Initial owner display name for headless bootstrap (defaults to `Administrator`). |
| `MLMS_STANDALONE__OWNER_EMAIL` | unset | Initial owner email. When set alongside `OWNER_PASSWORD`, `migrator bootstrap-standalone` initializes the organisation automatically and locks `/setup`. |
| `MLMS_STANDALONE__OWNER_PASSWORD` | unset | Initial owner password for headless bootstrap. |
| `MLMS_STANDALONE__SETUP_TOKEN` | unset | Optional one-time token protecting `POST /v1/public/setup` in standalone mode. When unset and uninitialized, `lms-api` generates and logs a random token at startup. |

### HTTP (`MLMS_HTTP__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_HTTP__HOST` | `0.0.0.0` | Listen address. |
| `MLMS_HTTP__PORT` | per binary (8080 `lms-api`, 8081 `platform-api`, 8090 `media-sfu`) | Listen port. |
| `MLMS_HTTP__REQUEST_TIMEOUT_SECS` | `30` | Per-request timeout. |
| `MLMS_HTTP__PERMISSIVE_CORS` | `false` | Allow any origin — only for a frontend dev server on a different origin than the API. Rejected outside `local`. |
| `MLMS_HTTP__TRUSTED_PROXY_HOPS` | `0` | Reverse proxies ahead of this service that append to `X-Forwarded-For`; affects which address rate limiting/lockout attribute a request to. |
| `MLMS_HTTP__TRUST_FORWARDED_HOST` | `false` | `lms-api` only: pick the organisation from `X-Forwarded-Host` (first value) instead of `Host` when the header is present. For a proxy that can't set `Host`, such as the web app's server routes under Docker Compose (which turns this on). |

### Control database (`MLMS_CONTROL_DATABASE__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_CONTROL_DATABASE__URL` | `postgres://mlms:mlms@localhost:5432/mlms_control` | The platform's own database: organisations, domains, platform staff. |
| `MLMS_CONTROL_DATABASE__MAX_CONNECTIONS` | `10` | Pool size. |
| `MLMS_CONTROL_DATABASE__ACQUIRE_TIMEOUT_SECS` | `5` | Pool checkout timeout. |

### Tenant databases (`MLMS_TENANT_DATABASES__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_TENANT_DATABASES__HOST` | `localhost` | Host/port services use to reach every tenant database (one database per organisation, same Postgres cluster). |
| `MLMS_TENANT_DATABASES__PORT` | `5432` | |
| `MLMS_TENANT_DATABASES__ADMIN_URL` | `postgres://mlms:mlms@localhost:5432/postgres` | Privileged connection (`CREATEDB`/`CREATEROLE`) — `provisioner` and `migrator` only. |
| `MLMS_TENANT_DATABASES__MAX_CONNECTIONS_PER_TENANT` | `5` | Pool size per tenant. |
| `MLMS_TENANT_DATABASES__POOL_IDLE_SECS` | `600` | Idle tenant pools close after this long. |

### Object storage (`MLMS_OBJECT_STORAGE__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_OBJECT_STORAGE__ENDPOINT` | `http://localhost:9000` | S3-compatible endpoint (RustFS/MinIO/Cloudflare R2). Unset to use real AWS S3. |
| `MLMS_OBJECT_STORAGE__REGION` | `us-east-1` | |
| `MLMS_OBJECT_STORAGE__ACCESS_KEY_ID` | `mlms` | |
| `MLMS_OBJECT_STORAGE__SECRET_ACCESS_KEY` | `mlms-dev-secret` | |
| `MLMS_OBJECT_STORAGE__BUCKET_PREFIX` | `mlms-local` | Tenant buckets are named `{prefix}-{tenant uuid}`. |
| `MLMS_OBJECT_STORAGE__KMS__ACCESS_KEY_ID` | unset | Real per-tenant AWS KMS encryption keys — set all three KMS vars together or not at all. Unset (the default, and the only way this has ever run) skips the KMS step; a tenant bucket keeps whatever default encryption the object store itself applies. |
| `MLMS_OBJECT_STORAGE__KMS__SECRET_ACCESS_KEY` | unset | |
| `MLMS_OBJECT_STORAGE__KMS__REGION` | unset (`us-east-1` once the other two are set) | |

### Secrets (`MLMS_SECRETS__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_SECRETS__ENCRYPTION_KEY` | a fixed dev-only key | 64 hex characters (32 bytes) used to seal tenant credentials at rest. **Must** be overridden outside `local` — `validate()` refuses the dev default there. |

### Auth (`MLMS_AUTH__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_AUTH__JWT_SECRET` | a fixed dev-only secret | HMAC secret for tenant access tokens, at least 32 bytes. **Must** differ from `live.room_token_secret` and `platform_auth.jwt_secret`, and be overridden outside `local`. |
| `MLMS_AUTH__ACCESS_TOKEN_TTL_SECS` | `900` | |
| `MLMS_AUTH__REFRESH_TOKEN_TTL_SECS` | `2592000` (30 days) | Each refresh restarts the period. |
| `MLMS_AUTH__REQUIRE_ADMIN_TWO_FACTOR` | `false` | Accounts that can manage org settings/roles/users must enrol in two-factor first. **Must** be `true` outside `local`. |

### Platform auth (`MLMS_PLATFORM_AUTH__*`)

Platform staff (the people who run Modern LMS — the Provisioner console) are a separate auth domain from tenant users.

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_PLATFORM_AUTH__JWT_SECRET` | a fixed dev-only secret | HMAC secret for platform-staff tokens, at least 32 bytes, distinct from `auth.jwt_secret` and `live.room_token_secret`. **Must** be overridden outside `local`. |
| `MLMS_PLATFORM_AUTH__ACCESS_TOKEN_TTL_SECS` | `900` | |
| `MLMS_PLATFORM_AUTH__REFRESH_TOKEN_TTL_SECS` | `2592000` (30 days) | |
| `MLMS_PLATFORM_AUTH__BOOTSTRAP_EMAIL` | unset (**`mlmsadmin` under `infra/docker/compose.yaml`** — see below) | Creates the first platform-staff (Provisioner) account at startup if none exists; never overwrites an existing one. |
| `MLMS_PLATFORM_AUTH__BOOTSTRAP_PASSWORD` | unset (**`mlmspassword` under Compose** — see below) | Paired with the email above. |

**Default dev Provisioner login:** while this project is under active development, `infra/docker/compose.yaml` (and `infra/docker/.env.example`'s `PLATFORM_BOOTSTRAP_EMAIL`/`PLATFORM_BOOTSTRAP_PASSWORD`) default these two to `mlmsadmin` / `mlmspassword`, so every fresh stack has a working login at `/platform-login` or `http://localhost:8081/console` without any setup — see the Quickstart at the top of the root README. Running `platform-api` directly (no Docker) leaves both unset unless you export them yourself. **Change or unset both before running anywhere but your own machine** — `validate()` already refuses the Rust-level dev secrets outside `local`, but these two bootstrap values aren't secrets `validate()` knows to reject, since a real deployment is expected to set its own.

### Live classes (`MLMS_LIVE__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_LIVE__ROOM_TOKEN_SECRET` | a fixed dev-only secret | HMAC secret for SFU room tokens, at least 32 bytes, distinct from `auth.jwt_secret`. **Must** be overridden outside `local`. |
| `MLMS_LIVE__ROOM_TOKEN_TTL_SECS` | `60` | Room tokens only admit a join, so they're short-lived. |
| `MLMS_LIVE__SIGNALLING_URL` | `ws://localhost:8090/v1/signal` | Client-facing; stays `localhost` even behind Docker Compose, since a browser on the host resolves it. |
| `MLMS_LIVE__STUN_URLS` | `["stun:localhost:3478"]` | |
| `MLMS_LIVE__TURN_URLS` | `["turn:localhost:3478?transport=udp", "turn:localhost:3478?transport=tcp"]` | |
| `MLMS_LIVE__TURN_SECRET` | a fixed dev-only secret | coturn `static-auth-secret`; must match coturn's own `--static-auth-secret` (`TURN_SECRET` in `infra/docker/.env.example`). **Must** be overridden outside `local`. |
| `MLMS_LIVE__TURN_CREDENTIAL_TTL_SECS` | `14400` (4 hours) | |
| `MLMS_LIVE__SFU__UDP_BIND` | `0.0.0.0:50000` | UDP socket carrying all WebRTC media. |
| `MLMS_LIVE__SFU__ANNOUNCE_IP` | unset (autodetects the primary interface) | ICE host candidate address — set this (e.g. `127.0.0.1`) whenever the autodetected address is wrong, which it always is inside a container. |
| `MLMS_LIVE__SFU__MAX_PARTICIPANTS_PER_ROOM` | `500` | |
| `MLMS_LIVE__SFU__UDP_BUFFER_BYTES` | `4194304` (4 MiB) | Capped by `net.core.rmem_max`/`wmem_max`. |
| `MLMS_LIVE__SFU__SEND_BATCH` | `64` | Datagrams per `sendmmsg` call; `1` disables batching. |
| `MLMS_LIVE__SFU__ENGINE_THREADS` | `0` (one per CPU) | Each shard needs its own published UDP port (`50000 + n`). |
| `MLMS_LIVE__SFU__ROOM_SPILL_AFTER` | `100` | Members of a room on its home shard before later viewers spill onto another shard. |
| `MLMS_LIVE__SFU__RTP_FORWARDING` | `true` | Forward RTP packets directly; `false` depacketises/repacketises per subscriber. |
| `MLMS_LIVE__SFU__TOP_N_AUDIO` | `3` | Loudest audio tracks forwarded per room (`0` = all). |
| `MLMS_LIVE__SFU__LAST_N_VIDEO` | `9` | Participants' video forwarded per room, hosts first then recent speakers (`0` = all). |
| `MLMS_LIVE__IDE_EXECUTOR_URL` | `http://localhost:2000` | Base URL of the sandboxed code-execution service (self-hosted Piston) the live-class integrated IDE's run endpoint (`live_ide.rs`) proxies to. Never reachable from a browser — only this backend calls it. Under `infra/docker/compose.yaml` this is already set to `http://piston:2000`; its languages are installed on `up` by the one-shot `piston-setup` service (see that file's own `piston` comment). |

### Mail (`MLMS_MAIL__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_MAIL__SMTP_URL` | `smtp://localhost:1025` | Mailpit locally. `smtps://user:password@host[?tls=required]` for a real provider. |
| `MLMS_MAIL__FROM` | `Modern LMS <no-reply@modernlms.localhost>` | |
| `MLMS_MAIL__SES__ACCESS_KEY_ID` | unset | Real Amazon SES v2 API credentials for sending-domain verification (separate from SMTP sending above). Set all three together or not at all; unset (the only way this has run) falls back to a scaffold token. |
| `MLMS_MAIL__SES__SECRET_ACCESS_KEY` | unset | |
| `MLMS_MAIL__SES__REGION` | unset (`us-east-1` once the other two are set) | |

### Push notifications (`MLMS_PUSH__*`)

Independent, optional providers — set every field for one or leave it fully unset; a partially-set provider is treated as unset and its pushes are logged instead of delivered.

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_PUSH__FCM_PROJECT_ID` | unset | Firebase project id, for Android/web push. |
| `MLMS_PUSH__FCM_CLIENT_EMAIL` | unset | Service account `client_email`. |
| `MLMS_PUSH__FCM_PRIVATE_KEY` | unset | Service account `private_key` (PEM). |
| `MLMS_PUSH__APNS_TEAM_ID` | unset | Apple Developer team id, for iOS push. |
| `MLMS_PUSH__APNS_KEY_ID` | unset | `.p8` auth key id. |
| `MLMS_PUSH__APNS_PRIVATE_KEY` | unset | `.p8` auth key contents (PEM). |
| `MLMS_PUSH__APNS_TOPIC` | unset | App bundle id, sent as `apns-topic`. |
| `MLMS_PUSH__APNS_SANDBOX` | `false` | Send to APNs's sandbox endpoint instead of production. |

### Video transcoding (`MLMS_TRANSCODE__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_TRANSCODE__FFMPEG_PATH` | unset | Path to `ffmpeg`, or `ffmpeg` to resolve from `$PATH`. Unset (the only way this has run) marks transcode jobs `failed` with a clear reason instead of attempting one. |

### Rate limits & lockout (`MLMS_RATE_LIMITS__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_RATE_LIMITS__LOGIN_PER_MINUTE` | `60` | Per client IP. |
| `MLMS_RATE_LIMITS__REFRESH_PER_MINUTE` | `300` | Per client IP. |
| `MLMS_RATE_LIMITS__SIGNUP_PER_HOUR` | `30` | Per client IP. |
| `MLMS_RATE_LIMITS__APPLICATIONS_PER_HOUR` | `20` | Public admissions applications + documents, per client IP. |
| `MLMS_RATE_LIMITS__LOCKOUT_THRESHOLD` | `5` | Failed sign-ins before a login name locks. |
| `MLMS_RATE_LIMITS__LOCKOUT_BASE_SECS` | `60` | First lockout; doubles with every further failure. |
| `MLMS_RATE_LIMITS__LOCKOUT_MAX_SECS` | `900` | |
| `MLMS_RATE_LIMITS__LOCKOUT_WINDOW_SECS` | `900` | Failures older than this stop counting. |

### Custom domains (`MLMS_DOMAINS__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_DOMAINS__CNAME_TARGET` | `custom.modernlms.localhost` | Hostname organisations point a `CNAME` at. |
| `MLMS_DOMAINS__MAX_PER_ORGANIZATION` | `5` | |
| `MLMS_DOMAINS__RECHECK_INTERVAL_SECS` | `21600` (6 hours) | How often active domains' ownership record is re-checked. |
| `MLMS_DOMAINS__MAX_FAILED_CHECKS` | `3` | Consecutive failures before a domain stops being served. |
| `MLMS_DOMAINS__INTERNAL_TOKEN` | a fixed dev-only token | Shared secret an edge proxy's on-demand TLS "ask" must present. At least 16 bytes; **must** be overridden outside `local`. |

### Signup (`MLMS_SIGNUP__*`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_SIGNUP__VERIFY_URL` | `http://localhost:3000/verify-email` | The web app's `/verify-email` page, which the emailed verification link points at (`?token=…` appended). |
| `MLMS_SIGNUP__VERIFICATION_TTL_SECS` | `86400` (24 hours) | |
| `MLMS_SIGNUP__RESEND_INTERVAL_SECS` | `60` | Shortest interval between two verification emails. |
| `MLMS_SIGNUP__MAX_SENDS` | `5` | Verification emails per signup, including the first. |

### Web app links (`MLMS_WEB__*`)

| Variable | Default | Notes |
|---|---|---|
| `MLMS_WEB__BASE_URL` | `http://localhost:3000` | The web app, for links in emails (admission portal, LMS sign-in): `{base}/apply?tenant={slug}`. Empty: links use the organisation's own host (`https://{slug}.{platform_domain}`) instead, for a deployment that serves the web app there. |

### Development fake email (`MLMS_FAKE_MAIL__*`)

Made-up inboxes for trying the platform without a real address (docs/plans/0001-signup-admissions-mail.md §3.2). Mail to `@{domain}` is stored in the control database by every service's mailer instead of going out over SMTP.

| Variable | Default | Notes |
|---|---|---|
| `MLMS_FAKE_MAIL__ENABLED` | `true` | Only takes effect in `local`, unless `ALLOW_OUTSIDE_LOCAL` is also set. |
| `MLMS_FAKE_MAIL__ALLOW_OUTSIDE_LOCAL` | `false` | Lets it run in `dev`/`staging` (then `JWT_SECRET` must be changed). Services refuse to start with fake mail active in `production`. |
| `MLMS_FAKE_MAIL__DOMAIN` | `fakemail.localhost` | Domain of every fake address. |
| `MLMS_FAKE_MAIL__JWT_SECRET` | dev-only value | Signs fake inbox sessions; distinct from every other secret. |
| `MLMS_FAKE_MAIL__SESSION_TTL_SECS` | `28800` (8 hours) | No refresh: sign in again after this. |
| `MLMS_FAKE_MAIL__CREATE_PER_HOUR` | `60` | Fake inboxes created per client IP per hour (`POST /v1/fake-mail/mailboxes`). |

### Background jobs (`MLMS_JOBS__*`, run by `workers`)

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_JOBS__ASSIGNMENT_REMINDER_LEAD_SECS` | `86400` (24 hours) | How long before `due_at` a reminder is scheduled/sent. |
| `MLMS_JOBS__CLASS_REMINDER_LEAD_SECS` | `900` (15 min) | Computed in the organisation's own timezone. |
| `MLMS_JOBS__MEETING_REMINDER_LEAD_SECS` | `900` (15 min) | |
| `MLMS_JOBS__MIGRATION_CHECK_INTERVAL_SECS` | `900` (15 min) | How often each tenant database's migration status is rechecked. |

### Event bus (`MLMS_NATS__*`) and shared rate-limit store (`MLMS_REDIS__*`)

Neither is load-bearing for correctness — every consumer still works, just less promptly/independently, if unreachable.

| Variable | Default | Purpose |
|---|---|---|
| `MLMS_NATS__URL` | `nats://localhost:4222` | Best-effort cross-process cache invalidation (tenant/domain status changes). |
| `MLMS_REDIS__URL` | `redis://localhost:6379` | Shared per-IP rate-limit counters across replicas. |

### Production requirements

Outside `MLMS_ENVIRONMENT=local`, [`Settings::validate`](backend/crates/config/src/lib.rs) refuses to start unless **all** of the following hold — this is enforced in code, not just documented here:

- `auth.jwt_secret`, `live.room_token_secret` and `platform_auth.jwt_secret` are each at least 32 bytes, mutually distinct, and not the built-in dev values.
- `secrets.encryption_key` is 64 hex characters and not the built-in dev value.
- `live.turn_secret` and `domains.internal_token` are not the built-in dev values (`internal_token` must also be at least 16 bytes, in every environment).
- `auth.require_admin_two_factor` is `true`.
- `http.permissive_cors` is `false`.
- If fake email is active outside `local` (`fake_mail.allow_outside_local`), `fake_mail.jwt_secret` is not the dev value; and fake email is never active in `production`.

## Docker Compose (`infra/docker/.env` / shell environment)

Read by `infra/docker/compose.yaml` itself (`${VAR:-default}` substitution), not by the Rust binaries directly — copy `infra/docker/.env.example` to `infra/docker/.env` and adjust. **Never use these defaults outside local dev.**

| Variable | Default | Purpose |
|---|---|---|
| `POSTGRES_USER` | `mlms` | Shared by the `postgres` service and every `MLMS_*_DATABASE*__URL` the backend services are given. |
| `POSTGRES_PASSWORD` | `mlms` | |
| `POSTGRES_DB` | `mlms_control` | |
| `RUSTFS_ACCESS_KEY` | `mlms` | S3-compatible storage (RustFS). |
| `RUSTFS_SECRET_KEY` | `mlms-dev-secret` | |
| `TURN_SECRET` | `mlms-dev-turn-secret` | coturn's own `--static-auth-secret`; must match `MLMS_LIVE__TURN_SECRET` above. |
| `PLATFORM_BOOTSTRAP_EMAIL` | `mlmsadmin` | See **Platform auth** above. |
| `PLATFORM_BOOTSTRAP_PASSWORD` | `mlmspassword` | See **Platform auth** above. |
| `SFU_ANNOUNCE_IP` | `127.0.0.1` | Passed through to `MLMS_LIVE__SFU__ANNOUNCE_IP` for the `media-sfu` service — only correct for a browser on the same host as Compose. |
| `NEXT_PUBLIC_DEV_TENANT_HOST` | `localhost:8080` | Passed as a `--build-arg` to the `web` service's image build — see the frontend section below. |
| `NEXT_PUBLIC_PLATFORM_API_HOST` | `localhost:8081` | Same, for the platform console. |
| `TENANT_API_INTERNAL_HOST` | `lms-api:8080` (hardcoded in `compose.yaml`, not overridable via `.env`) | Plain runtime env var (not `NEXT_PUBLIC_*`) on the `web` service: what the sign-in BFF route (`app/api/auth/login`) uses to reach `lms-api` *from inside the `web` container*, where "localhost" means the container itself, not the `lms-api` container a browser reaches via its published port. |
| `PLATFORM_API_INTERNAL_HOST` | `platform-api:8081` (same) | Same, for `app/api/platform-auth/login` reaching `platform-api`. |

## Frontend (`web/.env.local`, `NEXT_PUBLIC_*`)

Copy `web/.env.example` to `web/.env.local` for `npm run dev`/`npm run build`, or pass as `--build-arg`s to `infra/docker/frontend.Dockerfile` (same names). Every one of these is baked into the client bundle at build time — by definition none of them are secrets, and changing one means rebuilding, not just restarting.

| Variable | Default | Purpose |
|---|---|---|
| `NEXT_PUBLIC_API_SCHEME` | `http` | Scheme used to build every backend origin below. |
| `NEXT_PUBLIC_API_HOST_TEMPLATE` | unset | Production: per-tenant subdomain template, e.g. `{tenant}.api.example.com` — `{tenant}` is substituted with the organisation's slug. |
| `NEXT_PUBLIC_DEV_TENANT_HOST` | `localhost:8080` | Local dev only: `lms-api` resolves a tenant by `Host` header and there's no local DNS for per-tenant subdomains, so every request targets this one fixed dev tenant host instead — point it at whichever organisation you're testing against. |
| `NEXT_PUBLIC_DEFAULT_TENANT` | `dev` | Cosmetic fallback for persona-preview links before any tenant cookie is set; never sent to the backend. |
| `NEXT_PUBLIC_PLATFORM_API_ORIGIN` | unset | Production: the platform console's own full origin, e.g. `https://platform-api.example.com` (not tenant-scoped — one fixed origin for the whole deployment). |
| `NEXT_PUBLIC_PLATFORM_API_HOST` | `localhost:8081` | Local dev only, paired with `NEXT_PUBLIC_API_SCHEME` above. |

Two more, deliberately **not** `NEXT_PUBLIC_*`: the sign-in BFF routes (`app/api/auth/login`, `app/api/platform-auth/login`) run server-side in this app's own Node process, not the browser, so under Docker Compose they need `lms-api`/`platform-api`'s compose-network service names, not the `localhost:*` values above (those only resolve for a *browser* using the published ports). Unset outside Compose (where the server and the backend are the same `localhost`), so `npm run dev`/`npm run build` need neither:

| Variable | Default | Purpose |
|---|---|---|
| `TENANT_API_INTERNAL_HOST` | unset → falls back to `NEXT_PUBLIC_DEV_TENANT_HOST` | Overrides, for `app/api/auth/login` only, where it reaches `lms-api` from the server. Compose sets this to `lms-api:8080`. |
| `PLATFORM_API_INTERNAL_HOST` | unset → falls back to `NEXT_PUBLIC_PLATFORM_API_HOST` | Same, for `app/api/platform-auth/login` reaching `platform-api`. Compose sets this to `platform-api:8081`. |
| `PLATFORM_API_INTERNAL_ORIGIN` | unset → falls back to `NEXT_PUBLIC_PLATFORM_API_ORIGIN` | Production equivalent of the above, if the platform console's public origin isn't reachable from the frontend's own server (e.g. it's behind a CDN that only accepts browser traffic). |
