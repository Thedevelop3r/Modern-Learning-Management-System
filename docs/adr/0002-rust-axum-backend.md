# 0002. Rust + Axum for backend services

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §4

## Context

The backend must be fast, memory-efficient, safe and secure, and must serve a REST API, WebSockets (chat, presence, live-class signalling) and background workers. Rust is a given; the question is which web framework.

## Decision

- All backend services are written in **Rust** on the **Tokio** runtime.
- HTTP services use **Axum**, with cross-cutting concerns (auth, tenancy resolution, tracing, rate limiting, timeouts, compression) implemented as **Tower** layers.
- Database access uses **SQLx** against PostgreSQL (no heavy ORM).
- The public API is **REST + JSON**, versioned under `/v1`, documented as **OpenAPI 3.1** generated with **utoipa**; the Dart client is generated from that spec. Errors use **RFC 9457 Problem Details**.
- Real-time uses **WebSockets** served by Axum.
- Services start as a **modular monolith**: one Cargo workspace, domain crates with clean boundaries, several small binaries (`lms-api`, `platform-api`, `workers`, …). `media-sfu` is separate from day one.

## Alternatives considered

- **Actix Web** — very fast and mature, but its own conventions make reusing the Tower/Tokio middleware ecosystem less natural.
- **Poem / Salvo** — pleasant ergonomics, smaller communities; higher long-term risk.
- **Loco.rs** — Rails-like productivity, but opinionated in ways that conflict with database-per-tenant routing.
- **gRPC (Tonic) as public API** — browsers need a proxy for gRPC; kept as an option for internal service-to-service calls only.

## Consequences

- Excellent performance and memory safety; small container images.
- Compile times and the Rust learning curve are real costs — mitigated with clear crate boundaries, build caching and contributor guides.
- OpenAPI generation keeps the web client's types in sync with the API; reviewers watch for breaking API changes.
