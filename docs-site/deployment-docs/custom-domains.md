---
sidebar_position: 5
title: Custom domains
---

# Custom domains (operator view)

See [Enterprise → Custom domains & email](/enterprise/domains-and-email) for the admin-facing explanation. This page is the piece an **operator** running the edge needs to wire up.

## Two ways to issue TLS, per ADR 0007

- **Recommended**: [Cloudflare for SaaS (Custom Hostnames)](https://developers.cloudflare.com/cloudflare-for-platforms/cloudflare-for-saas/) — Cloudflare issues and renews certificates and applies WAF/DDoS protection once a hostname is verified. Minimal operational work on your side.
- **Portable fallback**: a self-hosted edge proxy with on-demand ACME TLS (Caddy, or Envoy + cert-manager), which must check whether a certificate request is for a legitimately active tenant domain before issuing one.

## The internal "is this domain allowed?" check

Whichever edge you run, before issuing a certificate for a hostname it has never seen, it must call:

```
GET /internal/domains/allowed?host=lms.hps.edu.pk
X-Internal-Token: <domains.internal_token>
```

on `platform-api`. A `200` means the domain is verified and active; anything else means don't issue a certificate for it. This exists specifically to stop someone from pointing an arbitrary hostname at your edge and harvesting a certificate for it through on-demand ACME.

**Never expose `/internal/*` publicly.** The `X-Internal-Token` header is defense in depth for an endpoint that should only ever be reachable from your own edge infrastructure, not a substitute for actually firewalling it off — see [Self-hosting checklist](./self-hosting-checklist).

## DNS records an admin is told to publish

- **Ownership verification**: `TXT _modernlms-verify.<domain> = <token>`.
- **Routing**: a `CNAME` (recommended, to a subdomain) or an apex record pointing at `domains.cname_target` (e.g. `custom.modernlms.app`).

Status progresses `pending_verification → verified → certificate_issued → active`, or `misconfigured` if DNS later breaks — see [Provisioning → The maintenance sweep](./provisioning#the-maintenance-sweep) for the re-check loop that drives that last transition automatically.
