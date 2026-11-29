---
sidebar_position: 1
title: Backend overview
slug: /intro
---

# Backend development

The backend is a Rust workspace at `backend/` built on [Axum](https://github.com/tokio-rs/axum), [sqlx](https://github.com/launchbadge/sqlx) and PostgreSQL. It's split into **services** (`backend/bins/`, things you run) and **shared crates** (`backend/crates/`, libraries they all depend on).

This section is for backend contributors. For the system-wide picture — how these services relate to the web frontend and to each other — see [Architecture](/architecture/intro). For the HTTP contract itself, see the [API Reference](/api/intro).

## Services at a glance

| Service | Port | Role |
|---|---|---|
| `lms-api` | 8080 | The tenant-facing API — the main product surface |
| `platform-api` | 8081 | Control plane: signup, tenant registry, platform console |
| `media-sfu` | 8090 (+ UDP) | Selective Forwarding Unit and signalling for live classes |
| `provisioner` | — (worker) | Allocates a database, bucket and role for each new organisation |
| `migrator` | — (CLI) | Applies SQL migrations, control and tenant |
| `workers` | — (worker) | Background jobs: reminders, video transcoding |

See [Services](./services) for what each one does in more depth, and [Crates](./crates) for the shared libraries underneath them.

## The two-database model

There is **one control database** (platform-wide state: organisations, domains, platform staff) and **one PostgreSQL database per tenant organisation** (that school's own users, courses, grades, everything). This is the single most important architectural fact about the backend — see [Multi-tenancy & configuration](./multi-tenancy-and-config) for the full picture, and [Architecture → Multi-tenancy model](/architecture/multi-tenancy) for why it was chosen over row-level security.

## Where to go next

- [Services](./services) — what each binary does, how it's started, what config it needs.
- [Crates](./crates) — the shared libraries (`auth`, `rbac`, `db`, `storage`, `secrets`, …) and what each provides.
- [Auth & RBAC](./auth-and-rbac) — JWTs, two-factor, permission keys and scopes.
- [Multi-tenancy & configuration](./multi-tenancy-and-config) — tenant resolution by host, the `MLMS_` env var system.
- [Migrations](./migrations) — the control/tenant split and the canary-batch rollout strategy.
- [Adding an endpoint](./adding-an-endpoint) — the concrete recipe for a new route, grounded in the existing codebase.
