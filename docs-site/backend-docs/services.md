---
sidebar_position: 2
title: Services (bins)
---

# Services

Six binaries live under `backend/bins/`. Each loads a typed `Settings` (see [Multi-tenancy & configuration](./multi-tenancy-and-config)) and either serves HTTP or runs a polling loop.

## `lms-api` — the tenant-facing API

The main product surface: accounts, academics, grading, live classes, admissions, and everything else a school's own users touch. Listens on **port 8080**.

Every `/v1` request is routed to an organisation by its `Host` header *before* any handler runs — see [Multi-tenancy & configuration](./multi-tenancy-and-config#tenant-resolution-by-host). Needs the full `Settings` set: control DB, tenant DB settings, auth, live, mail, push, jobs, signup, rate limits, domains, platform_auth, NATS, Redis, transcode.

Startup sequence: load settings → build `AppState` → spawn a background task subscribed to NATS tenant-status-change events (keeps the tenant cache warm ahead of its TTL) → best-effort connect to NATS for publishing its own custom-domain changes → best-effort connect to Redis so login/refresh/application rate limits are shared across replicas (falls back to per-process limiting if Redis is unreachable) → build the router → serve.

## `platform-api` — the control plane

Self-serve signup, the tenant/organisation registry, and the platform staff console (impersonation, support notes, audit log, migration-status dashboard). Listens on **port 8081**.

Needs: `control_database`, `mail`, `platform_auth`, `redis`, `nats`, `signup`, `rate_limits`.

Startup: load settings → lazily connect to the control database → build a `Mailer` → `bootstrap_staff` creates the first platform staff account if `platform_auth.bootstrap_email`/`bootstrap_password` are set and none exists yet → build `AppState` → best-effort NATS/Redis connects → serve.

## `media-sfu` — live-class media

The Selective Forwarding Unit and WebSocket signalling server for live classes: one UDP socket, publisher/subscriber transports per participant, simulcast/keyframe handling, last-N-video and top-N-audio forwarding. Its own doc comment calls it "Phase 0 spike scope" — see `docs/spikes/0001-live-sfu.md` in the repository for the design and measurements behind it.

Listens on **port 8090** plus a UDP socket for all WebRTC media (`live.sfu.udp_bind`). Routes: `/v1/signal` (WebSocket upgrade), `/health/live`, `/health/ready`, `/metrics` (Prometheus — **the only service that exposes one**), and in `Environment::Local` only, dev-tool routes `/dev`, `/dev/token`, `/dev/stats`.

Needs: `settings.live` — room-token secret/TTL, signalling URL, STUN/TURN, and nested `SfuSettings` (`udp_bind`, `announce_ip`, `max_participants_per_room`, `udp_buffer_bytes`, `send_batch`, `engine_threads`, `room_spill_after`, `rtp_forwarding`, `top_n_audio`, `last_n_video`). See [Deployment → Scaling the SFU](/deployment/scaling-the-sfu) for tuning these.

Startup: compute engine thread count (0 = one per CPU) → spawn the engine (`Shards::spawn`) → build `RoomTokenKeys` from `live.room_token_secret` → serve.

## `provisioner` — tenant allocation

Allocates resources for a newly signed-up organisation: a tenant Postgres database and role, an S3-compatible bucket (with an optional per-tenant KMS encryption key), and custom-domain verification scheduling. No HTTP server — it claims jobs from the control database's `provisioning_jobs` table with `FOR UPDATE SKIP LOCKED` (so multiple provisioner instances can run concurrently), polling every second, plus a maintenance sweep every 10 minutes that purges expired signups and re-checks due custom domains.

**Every provisioning step is idempotent** — a crashed or retried job simply runs again from wherever it left off. See [Architecture → Provisioning flow](/architecture/multi-tenancy#provisioning-a-new-organisation) for the full sequence and [Deployment → Provisioning](/deployment/provisioning) for the ops view.

Needs: `DomainSettings`, tenant-database admin connection settings, `secrets` (to seal the generated tenant DB password), object storage/KMS settings, NATS.

## `migrator` — schema migrations

A CLI, not a long-running service. Two subcommands:

- `migrator control` — applies every pending migration to the control database.
- `migrator tenants [--canary N] [--batch-size N]` — applies pending migrations to every `active`/`suspended` tenant database, oldest-created first, using a **canary-then-batch** rollout: the first `N` tenants (default 5) migrate one at a time, and if *any* canary tenant fails, the whole run aborts before touching the rest. Past the canary gate, the remainder migrate in batches (default size 50, purely for progress logging) where one tenant's failure never stops the batch or the rollout — only a canary failure is treated as "stop everything."

See [Migrations](./migrations) for the full rollout mechanics and why it's structured this way.

## `workers` — background jobs

Runs four job kinds per active tenant on one shared loop: assignment due-date reminders, weekly class reminders (timezone/DST-aware, computed in SQL via `AT TIME ZONE` against each organisation's own timezone), meeting reminders, and video transcoding (the only kind enqueued directly by `lms-api::content.rs`, rather than scanned for by due-time). All four share one `jobs` table per tenant database, via the generic `mlms_jobs` crate.

Deliberately simple at current scale: for every active organisation, schedule newly-due work, then claim and process one job of each kind, sequentially — not one task per tenant. NATS JetStream is the stated scale-up path if this becomes a bottleneck.

Needs: `JobsSettings` (reminder lead times, migration-check interval), `TranscodeSettings` (optional `ffmpeg_path` — unset means transcode jobs fail with a clear reason rather than hanging), mail/push settings (for sending the reminders themselves).
