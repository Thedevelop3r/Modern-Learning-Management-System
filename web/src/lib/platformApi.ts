/**
 * `platform-api` is a separate service from the tenant-scoped `lms-api` —
 * it isn't resolved per tenant by `Host` header
 * the way `lib/tenant.ts`'s `apiOriginForTenant` is; it's one fixed
 * origin for the whole platform console. `NEXT_PUBLIC_PLATFORM_API_ORIGIN`
 * overrides it outright (production); the dev default matches
 * `platform-api`'s own `DEFAULT_PORT` (8081, next to `lms-api`'s 8080).
 */

const DEFAULT_DEV_PLATFORM_HOST = "localhost:8081";
const DEFAULT_SCHEME = "http";

export function platformApiOrigin(): string {
  const override = process.env.NEXT_PUBLIC_PLATFORM_API_ORIGIN;
  if (override) return override;
  const scheme = process.env.NEXT_PUBLIC_API_SCHEME ?? DEFAULT_SCHEME;
  const host = process.env.NEXT_PUBLIC_PLATFORM_API_HOST ?? DEFAULT_DEV_PLATFORM_HOST;
  return `${scheme}://${host}`;
}

/**
 * Server-only counterpart to `platformApiOrigin`, for `app/api/
 * platform-auth/*`'s BFF route handlers, which run in this app's own Node
 * server rather than the browser. Under Docker Compose that server needs
 * `platform-api`'s compose-network service name (`platform-api:8081`),
 * not `NEXT_PUBLIC_PLATFORM_API_HOST`'s `localhost:8081` — that value
 * only resolves because a *browser* reaches `platform-api`'s published
 * port on the host machine, not because this server process can. Both
 * `PLATFORM_API_INTERNAL_ORIGIN`/`PLATFORM_API_INTERNAL_HOST` are unset
 * (falling back to the public values) everywhere except Compose, which
 * sets the latter on the `web` service. Deliberately not `NEXT_PUBLIC_*`:
 * must never be baked into the browser bundle, only read here at request
 * time.
 */
export function platformApiInternalOrigin(): string {
  const override = process.env.PLATFORM_API_INTERNAL_ORIGIN ?? process.env.NEXT_PUBLIC_PLATFORM_API_ORIGIN;
  if (override) return override;
  const scheme = process.env.NEXT_PUBLIC_API_SCHEME ?? DEFAULT_SCHEME;
  const host = process.env.PLATFORM_API_INTERNAL_HOST ?? process.env.NEXT_PUBLIC_PLATFORM_API_HOST ?? DEFAULT_DEV_PLATFORM_HOST;
  return `${scheme}://${host}`;
}
