# 0012. Redis / Valkey pub/sub for tenancy events

Date: 2027-01-01

## Status

Accepted — supersedes [ADR 0005](0005-nats-jetstream-messaging.md).

## Context

ADR 0005 introduced NATS JetStream for inter-service messaging. In practice,
durable background jobs live in PostgreSQL (`mlms-jobs`), leaving NATS with a
single responsibility: best-effort fan-out notifications (`tenancy.status_changed`
and `tenancy.domain_changed`) so `lms-api` replicas drop their 60-second
in-memory `TenantRegistry` cache immediately when an organisation is suspended,
reactivated, or has a custom domain changed.

Valkey (Redis-compatible) is already deployed in every environment for shared
rate limiting, and the `redis` crate is already in the backend dependency tree.

## Decision

Replace NATS with Redis/Valkey pub/sub in `mlms-tenancy::events`:

- Publish on `tenancy.status_changed` and `tenancy.domain_changed` using a
  shared `redis::aio::ConnectionManager`.
- Subscribe with `PSUBSCRIBE tenancy.*`.
- On pub/sub disconnect, reconnect in a loop and clear the in-memory
  `TenantRegistry` cache once on reconnect so no status or domain change missed
  during the disconnect gap survives in memory.
- Remove `async-nats` from the Rust workspace, `NatsSettings` from
  `mlms-config`, and the `nats` service from Docker Compose and Helm defaults.

## Consequences

- One fewer stateful service to deploy, monitor, and maintain in local
  development, CI, and production Kubernetes clusters.
- Smaller Rust dependency tree and faster backend builds.
- Cache invalidation semantics remain best-effort with the 60-second TTL as
  fallback, plus immediate full-cache invalidation on pub/sub reconnect.
