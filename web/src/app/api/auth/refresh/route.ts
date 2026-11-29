import { NextRequest, NextResponse } from "next/server";
import { fetchMe, refreshTokens } from "@/lib/api/auth";
import { ApiError } from "@/lib/api/http";
import type { Me, TokenResponse } from "@/lib/api/types";
import {
  DEFAULT_TENANT_SLUG,
  TENANT_COOKIE,
  apiOriginForTenantInternal,
  tenantForwardedHeaders,
} from "@/lib/tenant";
import { REFRESH_COOKIE, secureCookieFor } from "@/lib/auth/cookies";
import { RefreshGrace } from "@/lib/auth/refreshGrace";

type Restored = { tokens: TokenResponse; me: Me };

const grace = new RefreshGrace<Restored>();

/**
 * BFF session restore: exchanges the httpOnly refresh cookie for a new
 * access token (kept in memory client-side) after a full page load, and
 * rotates the cookie. Same contract as `../login`: the browser never sees
 * a refresh token.
 */
export async function POST(request: NextRequest) {
  const presented = request.cookies.get(REFRESH_COOKIE)?.value;
  if (!presented) {
    return NextResponse.json({ detail: "Not signed in." }, { status: 401 });
  }

  const tenantSlug = request.cookies.get(TENANT_COOKIE)?.value ?? DEFAULT_TENANT_SLUG;
  const origin = apiOriginForTenantInternal(tenantSlug);
  const headers = tenantForwardedHeaders(tenantSlug);

  try {
    const { tokens, me } = await grace.rotate(`${tenantSlug}:${presented}`, async () => {
      const tokens = await refreshTokens(origin, presented, headers);
      const me = await fetchMe(origin, tokens.access_token, headers);
      return { tokens, me };
    });
    const response = NextResponse.json({
      accessToken: tokens.access_token,
      expiresIn: tokens.expires_in,
      me,
    });
    response.cookies.set(REFRESH_COOKIE, tokens.refresh_token, {
      httpOnly: true,
      sameSite: "lax",
      secure: secureCookieFor(request),
      path: "/",
      maxAge: tokens.refresh_expires_in,
    });
    return response;
  } catch (error) {
    if (error instanceof ApiError) {
      const response = NextResponse.json(
        { detail: error.problem?.detail ?? error.message },
        { status: error.status },
      );
      // An expired, revoked or reused token will never work again.
      if (error.status === 401) response.cookies.set(REFRESH_COOKIE, "", { path: "/", maxAge: 0 });
      return response;
    }
    return NextResponse.json({ detail: "The backend is unreachable." }, { status: 502 });
  }
}
