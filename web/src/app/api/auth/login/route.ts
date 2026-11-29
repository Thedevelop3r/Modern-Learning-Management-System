import { NextRequest, NextResponse } from "next/server";
import { fetchMe, login } from "@/lib/api/auth";
import { ApiError } from "@/lib/api/http";
import { isTwoFactorChallenge } from "@/lib/api/types";
import {
  DEFAULT_TENANT_SLUG,
  TENANT_COOKIE,
  apiOriginForTenantInternal,
  tenantForwardedHeaders,
} from "@/lib/tenant";
import { REFRESH_COOKIE, secureCookieFor } from "@/lib/auth/cookies";

/**
 * BFF login: the browser never sees the refresh token. It's set as an
 * httpOnly cookie here; the response carries only the access token (kept
 * in memory client-side, see ADR 0011) and the
 * signed-in user.
 */
export async function POST(request: NextRequest) {
  const body = await request.json().catch(() => null);
  if (!body || typeof body.login !== "string" || typeof body.password !== "string") {
    return NextResponse.json({ detail: "login and password are required" }, { status: 422 });
  }

  const tenantSlug = request.cookies.get(TENANT_COOKIE)?.value ?? DEFAULT_TENANT_SLUG;
  const origin = apiOriginForTenantInternal(tenantSlug);
  const headers = tenantForwardedHeaders(tenantSlug);

  try {
    const result = await login(origin, body.login, body.password, headers);
    if (isTwoFactorChallenge(result)) {
      return NextResponse.json({ twoFactor: result });
    }

    const me = await fetchMe(origin, result.access_token, headers);
    const response = NextResponse.json({
      accessToken: result.access_token,
      expiresIn: result.expires_in,
      me,
    });
    response.cookies.set(REFRESH_COOKIE, result.refresh_token, {
      httpOnly: true,
      sameSite: "lax",
      secure: secureCookieFor(request),
      path: "/",
      maxAge: result.refresh_expires_in,
    });
    return response;
  } catch (error) {
    if (error instanceof ApiError) {
      return NextResponse.json(
        { detail: error.problem?.detail ?? error.message },
        { status: error.status },
      );
    }
    return NextResponse.json({ detail: "The backend is unreachable." }, { status: 502 });
  }
}
