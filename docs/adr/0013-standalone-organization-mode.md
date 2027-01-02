# 0013. Standalone Single-Organisation Mode

Date: 2027-01-01

## Status

Accepted

## Context

Modern LMS was originally built around a multi-tenant SaaS topology where
`platform-api` and `provisioner` manage organisation signups, tenant database
allocation, and subdomain/custom-domain routing across many institutions.

Individual schools, colleges, and universities also want to self-host Modern
LMS directly so that the institution itself is the sole administrator of the
instance, without running `platform-api`, `provisioner`, `pgbouncer`, or
wildcard DNS.

## Decision

Introduce a deployment mode switch (`MLMS_DEPLOYMENT__MODE` /
`NEXT_PUBLIC_DEPLOYMENT_MODE`) supporting both topologies from the same
codebase:

- **`multi_tenant` (default):** Preserves the existing `platform-api` +
  `provisioner` architecture unchanged.
- **`standalone`:**
  - `platform-api` and `provisioner` are not deployed.
  - `TenantRegistry::with_standalone(true)` resolves every request directly to
    the single provisioned organisation regardless of the incoming `Host`
    header, removing the need for wildcard subdomains.
  - Both initialization paths are supported using the same database schema:
    1. **Automated / headless:** `migrator bootstrap-standalone` creates the
       organisation, tenant database, S3 bucket, and initial `owner` account
       when `MLMS_STANDALONE__OWNER_EMAIL` and `MLMS_STANDALONE__OWNER_PASSWORD`
       are set.
    2. **Browser wizard:** When uninitialized, `lms-api` exposes
       `GET /v1/public/setup-status` and `POST /v1/public/setup` (protected by
       a one-time setup token) and `web/` redirects `/` to `/setup`. Once the
       organisation is created, `/setup` is permanently locked.
  - In `standalone` mode, `web/src/middleware.ts` disables `/provisioner`,
    `/platform-login`, `/signup`, and `/verify-email`, and the sign-in screen
    omits the organisation address field.

## Consequences

- Institutions can self-host Modern LMS with a single Compose file
  (`infra/docker/compose.standalone.yaml`) or Helm value
  (`global.deploymentMode=standalone`).
- Multi-tenant operators keep the full Provisioner console and self-service
  signup flow unchanged.
- Because both modes share identical tenant database schemas, an organisation
  can move between standalone and multi-tenant deployments using standard
  PostgreSQL dump/restore tooling.
