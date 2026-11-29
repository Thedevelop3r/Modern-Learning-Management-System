---
sidebar_position: 1
title: Architecture overview
slug: /intro
---

# Architecture

Modern LMS is one Next.js web frontend talking to a handful of Rust services, each tenant (school, college, university) strictly isolated behind its own database and storage bucket. This page is the map; the following pages go deeper on each piece.

## Service map

```
                          ┌─────────────────────────┐
  Next.js web  ─────────▶ │  lms-api        :8080   │──▶ tenant database (one per org)
  frontend                │  tenant-facing API        │──▶ tenant object storage bucket
                          └─────────────────────────┘
          │                         │
          │ (signup, tenant        │ NATS: tenant status / domain
          │  registry)             │  change notifications
          ▼                         ▼
  ┌─────────────────────────┐  ┌─────────────────────────┐
  │  platform-api   :8081   │  │  control database         │
  │  control plane/console   │──▶ (orgs, domains, staff,   │
  └─────────────────────────┘  │  platform staff)          │
                                └─────────────────────────┘
          ▲
          │ claims jobs from `provisioning_jobs`
  ┌─────────────────────────┐
  │  provisioner (worker)     │──▶ creates each tenant's DB, role, bucket
  └─────────────────────────┘

  ┌─────────────────────────┐        ┌─────────────────────────┐
  │  media-sfu      :8090   │◀──────▶│  Browser (WebRTC)          │
  │  live-class signalling   │        └─────────────────────────┘
  │  + media (UDP 50000+)   │
  └─────────────────────────┘

  ┌─────────────────────────┐
  │  workers (worker)         │──▶ reminders, video transcoding, per tenant database
  └─────────────────────────┘

  ┌─────────────────────────┐
  │  migrator (CLI)            │──▶ applies SQL migrations, control + tenant (canary batches)
  └─────────────────────────┘
```

See [Backend → Services](/backend/services) for what each of these does in detail, and [Deployment](/deployment/intro) for how they're actually run and scaled.

## The two things that make this architecture what it is

1. **A database and bucket per tenant, not row-level filtering in a shared one.** Every organisation's data lives in its own PostgreSQL database and its own object-storage bucket. See [Multi-tenancy model](./multi-tenancy) for why, and what it costs.
2. **An in-house Rust SFU for live classes**, not a hosted video provider. See [Live classes](./live-classes).

Both were deliberate, documented trade-offs — see [Architecture decisions](./decisions) for the full reasoning, including the alternatives considered and rejected.

## Frontend ↔ backend contract

- The web frontend never talks to one fixed API host. It resolves a tenant from the request's own host (or a dev-only query param/cookie) and treats that as the API origin for everything except signup, which goes to `platform-api` directly. See [Frontend → App architecture](/frontend/architecture).
- The contract itself is **OpenAPI 3.1**, generated server-side from the same `#[utoipa::path]` annotations that document each handler — see [API Reference](/api/intro). There's no separately-maintained API spec to drift from the implementation.
- Every request is authenticated with a short-lived JWT access token plus a persisted refresh token; tenant tokens and platform-staff tokens are entirely separate namespaces that can never be used for each other. See [Backend → Auth & RBAC](/backend/auth-and-rbac).

## Where to go next

- [Multi-tenancy model](./multi-tenancy) — database-per-tenant, provisioning, shared vs dedicated compute.
- [Live classes](./live-classes) — the SFU, signalling protocol, scaling knobs.
- [Security & data](./security-and-data) — encryption, secrets, compliance posture.
- [Architecture decisions](./decisions) — the ADR index, summarised.
