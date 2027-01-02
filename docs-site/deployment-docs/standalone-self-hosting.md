---
title: Standalone Self-Hosting (Single Organisation)
sidebar_label: Standalone Self-Hosting
---

# Standalone Self-Hosting (Single Organisation)

Modern LMS supports two deployment modes from the same codebase:

- **Multi-tenant mode (default):** Runs `platform-api` and `provisioner` so one deployment can host many organisations with self-service signup and a platform console at `/provisioner`.
- **Standalone mode:** Runs Modern LMS for a **single independent institution** without `platform-api`, `provisioner`, `pgbouncer`, or wildcard DNS. The organisation's Owner is the top-level administrator of the entire instance.

## Quick start with Docker Compose

From the repository root:

```sh
docker compose -f infra/docker/compose.standalone.yaml up -d --build
```

You can initialize the instance in either of two ways:

### Option 1: Browser `/setup` wizard (recommended for manual installs)

1. Start the stack without setting owner environment variables.
2. Check the `lms-api` startup logs for the generated one-time setup token (or set `STANDALONE_SETUP_TOKEN` in your `.env` beforehand):
   ```sh
   docker compose -f infra/docker/compose.standalone.yaml logs lms-api | grep setup_token
   ```
3. Open `http://localhost:3000`. You will be redirected to `/setup`.
4. Enter your institution name, type, country, timezone, administrator credentials, and the one-time setup token.
5. Once submitted, `/setup` is **permanently locked** and you can sign in at `http://localhost:3000` with your administrator account.

### Option 2: Automated / headless bootstrap (recommended for DevOps & CI)

Set these environment variables before starting the stack:

```sh
export STANDALONE_ORG_NAME="Al-Noor Academy"
export STANDALONE_ORG_KIND="school"          # school | college | university
export STANDALONE_COUNTRY_CODE="PK"
export STANDALONE_TIMEZONE="Asia/Karachi"
export STANDALONE_OWNER_NAME="Principal Admin"
export STANDALONE_OWNER_EMAIL="admin@alnoor.edu"
export STANDALONE_OWNER_PASSWORD="change-me-strong-password"

docker compose -f infra/docker/compose.standalone.yaml up -d --build
```

The `migrator` container runs `migrator bootstrap-standalone`, which creates the organisation, tenant database, storage bucket, and initial Owner account automatically. Because an organisation already exists, `/setup` is disabled from the start.

## Kubernetes (Helm)

In [`infra/helm/modern-lms/values.yaml`](https://github.com/Thedevelop3r/Modern-Learning-Management-System/blob/main/infra/helm/modern-lms/values.yaml), set:

```yaml
global:
  deploymentMode: standalone

ingress:
  hosts:
    web: lms.myschool.edu
    lmsApi: api.lms.myschool.edu
    mediaSfu: sfu.lms.myschool.edu
```

When `global.deploymentMode` is `standalone`, the chart skips deploying `platform-api` and `provisioner`, configures `web` with `NEXT_PUBLIC_DEPLOYMENT_MODE=standalone`, and runs the pre-install/pre-upgrade migrator job with `bootstrap-standalone`.

## Environment variable reference

| Variable | Service | Description |
|---|---|---|
| `MLMS_DEPLOYMENT__MODE` | Backend | `multi_tenant` (default) or `standalone` |
| `MLMS_STANDALONE__ORG_NAME` | `migrator` | Organisation display name for headless bootstrap |
| `MLMS_STANDALONE__ORG_SLUG` | `migrator` | Optional URL slug (derived from `ORG_NAME` if omitted) |
| `MLMS_STANDALONE__ORG_KIND` | `migrator` | `school`, `college`, or `university` (default: `school`) |
| `MLMS_STANDALONE__COUNTRY_CODE` | `migrator` | ISO-2 country code (default: `US`) |
| `MLMS_STANDALONE__TIMEZONE` | `migrator` | IANA timezone (default: `UTC`) |
| `MLMS_STANDALONE__DEFAULT_LOCALE` | `migrator` | Default locale, e.g. `en`, `ar`, `ur` (default: `en`) |
| `MLMS_STANDALONE__OWNER_NAME` | `migrator` | Initial owner display name |
| `MLMS_STANDALONE__OWNER_EMAIL` | `migrator` | Initial owner email (enables headless bootstrap) |
| `MLMS_STANDALONE__OWNER_PASSWORD` | `migrator` | Initial owner password (enables headless bootstrap) |
| `MLMS_STANDALONE__SETUP_TOKEN` | `lms-api` | Optional one-time token for `/setup` (auto-generated and logged if omitted) |
| `NEXT_PUBLIC_DEPLOYMENT_MODE` | `web` | `multi_tenant` (default) or `standalone` |
| `NEXT_PUBLIC_API_URL` | `web` | Direct `lms-api` origin used in standalone mode (no subdomain template required) |
