---
sidebar_position: 11
title: Platform API
---

# Platform API

All of these run on `platform-api` (port 8081 locally), not `lms-api`. Paths under `/v1/platform/*` require a **platform-staff** bearer token — a completely separate login and token namespace from tenant users; see [Backend → Auth & RBAC](/backend/auth-and-rbac#platform-staff-auth-is-a-separate-namespace-entirely).

## Signup (`signup.rs`)

| Method | Path | Description |
|---|---|---|
| POST | `/v1/signup` | Signup accepted; a verification link was sent to the admin |
| POST | `/v1/signup/verify` | Address verified; the workspace is being provisioned |
| POST | `/v1/signup/resend` | A new link was sent if the signup is awaiting verification |
| GET | `/v1/signup/slug-availability` | Whether an organisation address is free, for live feedback while typing. Advice only: signup itself still decides |
| GET | `/v1/organizations/{slug}/status` | Current status |

All public — no auth. This is the flow a new school goes through before it has any users at all.

## Platform staff auth (`staff_auth.rs`, `staff.rs`)

| Method | Path | Description |
|---|---|---|
| POST | `/v1/platform/auth/login` | Signed in |
| POST | `/v1/platform/auth/refresh` | New tokens; the presented refresh token no longer works |
| POST | `/v1/platform/auth/logout` | Signed out |
| POST | `/v1/platform/auth/change-password` | Password changed |
| GET | `/v1/platform/me` | Current staff member |
| POST | `/v1/platform/staff` | Staff account created (admin only) |
| GET | `/v1/platform/staff` | Staff accounts |
| PATCH | `/v1/platform/staff/{id}` | Status updated (admin only) |

## Tenant registry & console (`organizations.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/platform/organizations` | Organisations |
| GET | `/v1/platform/organizations/{id}` | Organisation detail |
| GET | `/v1/platform/organizations/{id}/usage` | Current resource usage |
| POST | `/v1/platform/organizations/{id}/suspend` | Suspended (admin only) |
| POST | `/v1/platform/organizations/{id}/reactivate` | Reactivated (admin only) |
| POST | `/v1/platform/organizations/{id}/impersonate` | A tenant access token for the user (admin only) |
| GET | `/v1/platform/organizations/{id}/support-notes` | Notes, newest first |
| POST | `/v1/platform/organizations/{id}/support-notes` | Added |

See [Enterprise → Platform console](/enterprise/platform-console) for what each of these means from an operator's point of view.

## Migration status (`migrations.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/platform/migrations` | Migration status |

Backs the console's "Migrations" tab — a cached view of how each tenant database's schema compares to the latest migration, rather than querying every tenant database per request.

## Audit log (`audit.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/platform/audit-log` | Audit entries, newest first |

The **platform-side** audit log — every console action (suspend, impersonate, support note, …), visible only to platform staff. Distinct from the tenant-side `/v1/audit-log` each organisation's own admins see.

## Internal (`internal.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/internal/domains/allowed` | An active custom domain; a certificate may be issued |

Requires an `X-Internal-Token` header matching `domains.internal_token` — meant to be called only by an edge proxy doing on-demand TLS issuance, never exposed publicly. See [Deployment → Custom domains](/deployment/custom-domains).
