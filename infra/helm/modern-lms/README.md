# Modern LMS Helm Chart

Production Kubernetes deployment for Modern LMS (`lms-api`, `platform-api`, `provisioner`, `workers`, `media-sfu`, `migrator`, and `web`). Postgres, Redis/Valkey, and S3-compatible object storage are expected as external managed services.

Set `global.deploymentMode: standalone` to deploy for a single independent organisation without `platform-api` or `provisioner` (see `docs-site/deployment-docs/standalone-self-hosting.md`).

## Prerequisites

1. Create a Kubernetes Secret (default name `modern-lms-secrets`) with the sensitive configuration keys documented in `docs-site/deployment-docs/env.md`:

```bash
kubectl create secret generic modern-lms-secrets \
  --from-literal=MLMS_CONTROL_DATABASE__URL="postgres://..." \
  --from-literal=MLMS_TENANT_DATABASES__ADMIN_URL="postgres://..." \
  --from-literal=MLMS_SECRETS__ENCRYPTION_KEY="<64-hex-chars>" \
  --from-literal=MLMS_JWT__SECRET="<strong-random-secret>" \
  --from-literal=MLMS_OBJECT_STORAGE__ACCESS_KEY_ID="..." \
  --from-literal=MLMS_OBJECT_STORAGE__SECRET_ACCESS_KEY="..." \
  --from-literal=MLMS_MAIL__SMTP_URL="smtps://..."
```

2. Install or upgrade the chart:

```bash
helm upgrade --install modern-lms ./infra/helm/modern-lms \
  --namespace modern-lms --create-namespace \
  -f my-values.yaml
```

The `migrator` runs automatically as a `pre-install,pre-upgrade` Helm hook Job before deployments roll out.
