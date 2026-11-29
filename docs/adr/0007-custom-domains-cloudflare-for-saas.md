# 0007. Custom domains via Cloudflare for SaaS

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §5

## Context

Organisations must be able to serve the LMS on their own domains (e.g. `hps.com`, `lms.hps.edu.pk`) with automatic HTTPS and full branding. There may be thousands of custom hostnames.

## Decision

- Every tenant always has a platform subdomain `{slug}.modernlms.app`.
- Custom domains are attached via **Cloudflare for SaaS (Custom Hostnames)**: the school adds a CNAME (subdomain, recommended) or apex record plus a TXT ownership-verification record; Cloudflare issues and renews certificates and applies WAF/DDoS protection.
- The control DB `domains` table maps `hostname → tenant_id` with verification and TLS status; tenant resolution middleware uses it.
- API and WebSockets are served on the same host (`/api`, `/ws`) to avoid CORS and third-party-cookie issues.
- The web app is shared; branding is loaded from `GET /v1/public/tenant-config` by host.
- **Fallback / portability:** an edge proxy with on-demand ACME TLS (Caddy or Envoy + cert-manager) gated by an internal "is this domain verified?" endpoint.

## Alternatives considered

- **cert-manager HTTP-01 per hostname in-cluster** — workable but more operational load and rate-limit management at scale.
- **Subdomains only** — simplest, but does not meet the requirement.

## Consequences

- Minimal certificate operations for us; edge protection included.
- Adds a Cloudflare dependency and per-hostname cost at scale; the on-demand TLS option keeps self-hosted installations independent of Cloudflare.
- Periodic re-verification and auto-disable are needed to prevent stale-DNS domain takeover.
