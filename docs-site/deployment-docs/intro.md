---
sidebar_position: 1
title: Deployment overview
slug: /intro
---

# Deployment & operations

This section is for whoever runs Modern LMS: a provisioner setting up local dev, a platform operator running it in production, or a team self-hosting it for their own institution.

## At a glance

- **Six services** to run: `lms-api`, `platform-api`, `media-sfu`, `provisioner`, `workers` (long-running), and `migrator` (a CLI, run on demand). See [Backend → Services](/backend/intro) for what each does.
- **Dependencies**: PostgreSQL, PgBouncer, Redis/Valkey, NATS (JetStream), S3-compatible object storage, coturn (TURN/STUN), an SMTP relay.
- **Configuration** is entirely environment variables, prefixed `MLMS_` — see [Configuration reference](./configuration).
- **One region at launch** (per [ADR 0004](/architecture/decisions)): Hetzner, Germany, on k3s, with Cloudflare for DNS/CDN/custom domains. The tenant registry records a region per tenant from day one, so adding regions is a deployment, not a redesign.

## Where to go next

- [Local development stack](./local-dev-stack) — the Docker Compose stack, what each service is for, and the backend Dockerfile.
- [Configuration reference](./configuration) — every `MLMS_*` environment variable, section by section.
- [Provisioning](./provisioning) — how a new tenant gets its database, bucket and role, from an operator's point of view.
- [Custom domains](./custom-domains) — the edge-proxy/on-demand-TLS integration point (`/internal/domains/allowed`).
- [Scaling the SFU](./scaling-the-sfu) — tuning `media-sfu` for room size and load.
- [Migrations & releases](./migrations-and-releases) — how to roll out a schema change and a new backend version safely.
- [Observability](./observability) — logs, health checks, and the one Prometheus endpoint that exists today.
- [Self-hosting checklist](./self-hosting-checklist) — what to change before a non-local deployment will even start.
