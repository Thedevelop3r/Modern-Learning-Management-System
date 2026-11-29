"use client";

import { DEFAULT_TENANT_SLUG, TENANT_COOKIE, apiOriginForTenant } from "@/lib/tenant";

/** The organisation this browser is pinned to (`?tenant=` or the sign-in form), if any. */
export function currentTenantSlug(): string | null {
  return readCookie(TENANT_COOKIE);
}

/** Pins this browser to an organisation, the same cookie `middleware.ts` sets from `?tenant=`. */
export function setTenantSlug(slug: string): void {
  document.cookie = `${TENANT_COOKIE}=${encodeURIComponent(slug)}; path=/; samesite=lax`;
}

function readCookie(name: string): string | null {
  if (typeof document === "undefined") return null;
  const match = document.cookie.match(new RegExp(`(?:^|; )${name}=([^;]*)`));
  return match ? decodeURIComponent(match[1]) : null;
}

/**
 * Same tenant resolution as the BFF route handlers (`lib/tenant.ts`), but
 * for calls made directly from the browser to the backend — reads the
 * non-httpOnly tenant cookie `middleware.ts` sets from `?tenant=`.
 *
 * Direct browser → backend calls also need the backend's CORS policy to
 * allow this app's origin.
 */
export function clientApiOrigin(): string {
  return apiOriginForTenant(readCookie(TENANT_COOKIE) ?? DEFAULT_TENANT_SLUG);
}
