---
sidebar_position: 2
title: Local development stack
---

# Local development stack

:::tip
Something not starting? See [Troubleshooting the local stack](./troubleshooting).
:::

```sh
cp infra/docker/.env.example infra/docker/.env
docker compose -f infra/docker/compose.yaml --env-file infra/docker/.env up -d
```

## Services

| Service | Image | Host ports | Purpose |
|---|---|---|---|
| `postgres` | `postgres:17-alpine` | `5432` | Control + tenant Postgres cluster. `POSTGRES_USER`/`PASSWORD` default to `mlms`/`mlms`, `POSTGRES_DB=mlms_control`. |
| `pgbouncer` | `edoburu/pgbouncer:latest` | `6432` | Connection pooler in front of Postgres (see below for why). |
| `valkey` | `valkey/valkey:8-alpine` | `6379` | Redis-compatible store (`--appendonly yes`) — shared per-IP rate limiting. |
| `nats` | `nats:2-alpine` | `4222` (client), `8222` (HTTP monitor) | Event bus, JetStream enabled. |
| `rustfs` | `rustfs/rustfs:latest` | `9000` (S3 API), `9001` (console) | S3-compatible object storage for tenant buckets. `RUSTFS_ACCESS_KEY`/`SECRET_KEY` default to `mlms`/`mlms-dev-secret`. Replaced MinIO after quay.io began 401ing anonymous pulls of the pinned MinIO tag. |
| `coturn` | `coturn/coturn:latest` | `3478` (TCP+UDP), `49160–49200/udp` | TURN/STUN for live-class WebRTC. `--use-auth-secret --static-auth-secret=${TURN_SECRET}`. |
| `mailpit` | `axllent/mailpit:latest` | `1025` (SMTP), `8025` (web UI) | Local SMTP catch-all — every email the stack sends lands here, nothing leaves the machine. |

`.env.example` — **never use these values outside local development**:

```
POSTGRES_USER=mlms
POSTGRES_PASSWORD=mlms
POSTGRES_DB=mlms_control
RUSTFS_ACCESS_KEY=mlms
RUSTFS_SECRET_KEY=mlms-dev-secret
TURN_SECRET=mlms-dev-turn-secret
```

Named volumes persist state across restarts: `postgres-data`, `valkey-data`, `nats-data`, `rustfs-data`.

## Why PgBouncer is configured the way it is

`infra/docker/pgbouncer.ini` uses a **wildcard database entry**, `* = host=postgres port=5432 auth_user=mlms`, rather than the pooler image's own env-var-driven per-database config generator — deliberately, because the generator can't express "every database on this server," and the provisioner creates a new tenant database on demand. The wildcard means nothing in PgBouncer's config needs to change when a tenant is provisioned.

Authentication works the same way: `auth_query = SELECT usename, passwd FROM pg_shadow WHERE usename=$1` lets PgBouncer authenticate *any* Postgres role — including one it's never seen before — by querying `pg_shadow` directly as the superuser, rather than needing every tenant's role added to a static userlist.

`pool_mode = transaction` with `max_prepared_statements = 100` (PgBouncer 1.21+) lets sqlx's server-side prepared statements survive transaction-level pooling.

## The backend Dockerfile

`infra/docker/backend.Dockerfile` is a multi-stage build producing one minimal image per binary:

```sh
docker build -f infra/docker/backend.Dockerfile --build-arg BIN=lms-api -t mlms/lms-api .
```

- **Build stage**: `rust:1.97-slim`, `cargo build --release --locked --bin "${BIN}"`, with cargo registry and target-dir caches mounted for speed.
- **Runtime stage**: `gcr.io/distroless/cc-debian12:nonroot` — no shell, no package manager, runs as a non-root user. `EXPOSE 8080`, `ENTRYPOINT ["/service"]`.

See [Migrations & releases](./migrations-and-releases) for rolling these images out.

## Running the services

```sh
cd backend
cargo run --bin migrator -- control   # create/upgrade the control database schema
cargo run --bin platform-api          # http://localhost:8081 — signup
cargo run --bin provisioner           # creates tenant databases, roles and buckets
cargo run --bin lms-api               # http://localhost:8080 — tenant-facing API
cargo run --bin media-sfu             # http://localhost:8090 — live-class signalling, media on UDP 50000
cargo run --bin migrator -- tenants   # upgrade every tenant database after schema changes
```

Each HTTP service exposes `/health/live`, `/health/ready`, `/openapi.json` and interactive docs at `/docs`. See the repository's development guide (`docs/development.md`) for the full signup-and-login walkthrough and how to try a live class.
