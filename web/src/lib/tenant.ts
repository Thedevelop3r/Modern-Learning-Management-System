/**
 * Local-dev tenant resolution workaround.
 *
 * The backend resolves a tenant purely from the request's `Host` header
 * (`lms-api`'s `tenant::resolve_tenant`) — there is no header/query
 * override. In production, each tenant gets a real subdomain
 * (`NEXT_PUBLIC_API_HOST_TEMPLATE="{tenant}.api.example.com"`) and this
 * module builds the right origin per tenant. Without DNS for that in
 * local dev, every request instead targets one fixed dev tenant host
 * (`NEXT_PUBLIC_DEV_TENANT_HOST`, e.g. an `/etc/hosts` entry pointing a
 * real hostname at the local backend) — fine for developing one tenant
 * at a time, not a general multi-tenant dev workflow. That gap is
 * tracked, not silently papered over.
 */

export type DeploymentMode = "multi_tenant" | "standalone";

export const DEPLOYMENT_MODE: DeploymentMode =
  process.env.NEXT_PUBLIC_DEPLOYMENT_MODE === "standalone" ? "standalone" : "multi_tenant";

export function isStandaloneMode(): boolean {
  return DEPLOYMENT_MODE === "standalone";
}

const DEFAULT_DEV_TENANT_HOST = "localhost:8080";
const DEFAULT_SCHEME = "http";

export function apiOriginForTenant(tenantSlug: string | null | undefined): string {
  const standaloneUrl = process.env.NEXT_PUBLIC_API_URL;
  if (isStandaloneMode() && standaloneUrl) {
    return standaloneUrl.replace(/\/+$/, "");
  }

  const scheme = process.env.NEXT_PUBLIC_API_SCHEME ?? DEFAULT_SCHEME;
  const template = process.env.NEXT_PUBLIC_API_HOST_TEMPLATE;

  if (!isStandaloneMode() && template && tenantSlug) {
    return `${scheme}://${template.replace("{tenant}", tenantSlug)}`;
  }

  const devHost = process.env.NEXT_PUBLIC_DEV_TENANT_HOST ?? DEFAULT_DEV_TENANT_HOST;
  return `${scheme}://${devHost}`;
}

/**
 * Server-only counterpart to `apiOriginForTenant`, for the BFF route
 * handlers below (`app/api/auth/*`) that run in this app's own Node
 * server rather than the browser. Those handlers need `lms-api`'s address
 * as reachable *from this server process* — under Docker Compose, that's
 * the compose network's service name (`lms-api:8080`), not
 * `NEXT_PUBLIC_DEV_TENANT_HOST`'s `localhost:8080`, which only works
 * because a *browser* reaches `lms-api`'s published port on the host
 * machine. `TENANT_API_INTERNAL_HOST` is unset (so this falls back to the
 * same value as `apiOriginForTenant`) everywhere except Compose, which
 * sets it on the `web` service. Deliberately not `NEXT_PUBLIC_*`: it must
 * never be baked into the browser bundle, only read at request time here.
 */
export function apiOriginForTenantInternal(tenantSlug: string | null | undefined): string {
  const scheme = process.env.NEXT_PUBLIC_API_SCHEME ?? DEFAULT_SCHEME;
  // Checked before the template: under Compose the template's per-tenant
  // hosts (`{tenant}.modernlms.localhost`) only resolve in a browser on the
  // host, never inside this container. The tenant then travels in
  // `X-Forwarded-Host` instead (`tenantForwardedHeaders`).
  const internalHost = process.env.TENANT_API_INTERNAL_HOST;
  if (internalHost) {
    return `${scheme}://${internalHost}`;
  }

  const standaloneUrl = process.env.NEXT_PUBLIC_API_URL;
  if (isStandaloneMode() && standaloneUrl) {
    return standaloneUrl.replace(/\/+$/, "");
  }

  const template = process.env.NEXT_PUBLIC_API_HOST_TEMPLATE;
  if (!isStandaloneMode() && template && tenantSlug) {
    return `${scheme}://${template.replace("{tenant}", tenantSlug)}`;
  }

  const devHost = process.env.NEXT_PUBLIC_DEV_TENANT_HOST ?? DEFAULT_DEV_TENANT_HOST;
  return `${scheme}://${devHost}`;
}

const DEFAULT_PLATFORM_DOMAIN = "modernlms.localhost";

/**
 * Server-only: names the organisation for `lms-api` when the request can't
 * do it through `Host` — `apiOriginForTenantInternal`'s
 * `TENANT_API_INTERNAL_HOST` (`lms-api:8080` under Compose) carries no
 * tenant. `lms-api` only reads this header when its own
 * `http.trust_forwarded_host` is on (Compose turns it on); otherwise it's
 * ignored and `Host` decides, exactly as before.
 */
export function tenantForwardedHeaders(tenantSlug: string | null | undefined): Record<string, string> {
  if (isStandaloneMode() || !tenantSlug) return {};
  const platformDomain = process.env.PLATFORM_DOMAIN ?? DEFAULT_PLATFORM_DOMAIN;
  return { "X-Forwarded-Host": `${tenantSlug}.${platformDomain}` };
}

export const TENANT_COOKIE = "mlms_tenant";
export const DEFAULT_TENANT_SLUG = process.env.NEXT_PUBLIC_DEFAULT_TENANT ?? "dev";
