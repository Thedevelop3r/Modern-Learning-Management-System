---
sidebar_position: 10
title: Domains & admin
---

# Domains & admin

Modern LMS is free: there are no plans, subscriptions, add-ons or usage
limits, so there is no billing or entitlements API.

## Custom domains (`domains.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/domains` | The organisation's custom domains, primary first |
| POST | `/v1/domains` | Added; create the DNS records, then verify |
| POST | `/v1/domains/{hostname}/verify` | Verified and served |
| PATCH | `/v1/domains/{hostname}` | Updated |
| DELETE | `/v1/domains/{hostname}` | Removed; the domain is no longer served |

## Sending-domain email (`mail_domains.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/mail-domain` | The sending domain and its DNS records |
| POST | `/v1/mail-domain` | Added; publish the DNS records, then verify |
| DELETE | `/v1/mail-domain` | Removed |
| POST | `/v1/mail-domain/verify` | Verified |

See [Enterprise → Custom domains & email](/enterprise/domains-and-email) for the DKIM/SPF/DMARC verification flow explained for an admin, not a developer.

## Audit log (`audit.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/audit-log` | Audit entries, newest first |

This is the **tenant-side** audit log, visible to an organisation's own admins. Platform staff actions (suspend, impersonate, …) are recorded separately in a platform-side log visible only via the platform console — see [Platform API](./platform-api).
