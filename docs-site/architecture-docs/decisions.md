---
sidebar_position: 5
title: Architecture decisions
---

# Architecture decisions

Significant, lasting decisions are recorded as Architecture Decision
Records (ADRs) in the repository's `docs/adr/` folder. An accepted ADR is
not edited; a changed decision gets a new ADR that replaces the old one.
This page summarises each one. Read the file in `docs/adr/` for the full
context, alternatives and consequences.

### 0001 — Record architecture decisions
Establishes the practice itself: one file per significant decision,
numbered in order, never edited after it is accepted.

### 0002 — Rust and Axum for backend services
All backend services are Rust on Tokio, with HTTP through Axum and Tower
middleware, and database access through SQLx (no heavy ORM). The REST and
JSON `/v1` API is documented as OpenAPI through `utoipa`, with RFC 9457
error bodies, and real-time traffic runs over WebSockets. One Cargo
workspace builds several small services from shared crates. Considered and
rejected: Actix Web, Poem and Salvo, Loco.rs, and gRPC as the public API.

### 0003 — A database and bucket per tenant
Every organisation gets its own database and storage bucket, while the
application services are shared. Rejected: one shared database with a
`tenant_id` column and row-level security (one missed filter leaks data
between schools), and a schema per tenant (still one failure and backup
domain). See [Multi-tenancy model](./multi-tenancy) for the full picture.

### 0005 — NATS JetStream for events and jobs
One lightweight system covers pub/sub, streams and durable work queues.
Chosen over Kafka (too heavy at this scale), RabbitMQ, Redis Streams and a
Postgres-backed queue. Domain events go through a transactional outbox, so
none are lost; subjects are namespaced per tenant and domain.

### 0006 — Own Rust SFU for live classes, LiveKit as fallback
An in-house SFU built on `str0m`. The signalling protocol is kept
independent of the SFU itself, so switching to LiveKit would stay contained
if it were ever needed. See [Live classes](./live-classes).

### 0007 — Custom domains
Custom hostnames through Cloudflare for SaaS (automatic certificates, WAF
and DDoS protection included), with a portable alternative: an edge proxy
doing on-demand TLS, gated by an internal "is this domain verified?" check.
API and WebSockets share the app's host, which avoids CORS and third-party
cookie problems.

### 0008 — Organisation email through Google Workspace or Microsoft 365
Transactional email goes through Amazon SES with each organisation's
verified domain. Real mailboxes (`student@school.edu`) are created in the
institution's own Google Workspace or Microsoft 365, rather than hosted by
this project. A self-hosted mail option (Stalwart) remains a possible later
addition.

### 0010 — Single monorepo
Backend, web app, infrastructure and documentation live in one repository,
so an API change and its client update land together.

### 0011 — Next.js web app as the only client
The only client is the Next.js app in `web/` (React 19, TypeScript, MUI,
TanStack Query), including signup, the admission portal and the platform
console. Refresh tokens stay in HTTP-only cookies set by the app's own
server routes. See [Frontend](/frontend/intro).

Numbers 0004 and 0009 were withdrawn and are not reused.
