import { NextRequest, NextResponse } from "next/server";
import { platformMe, platformRefreshTokens } from "@/lib/api/platformAuth";
import { ApiError } from "@/lib/api/http";
import type { PlatformMe, PlatformTokenResponse } from "@/lib/api/types";
import { PLATFORM_REFRESH_COOKIE, secureCookieFor } from "@/lib/auth/cookies";
import { RefreshGrace } from "@/lib/auth/refreshGrace";
import { platformApiInternalOrigin } from "@/lib/platformApi";

type Restored = { tokens: PlatformTokenResponse; me: PlatformMe };

const grace = new RefreshGrace<Restored>();

/**
 * BFF session restore for platform staff: exchanges the httpOnly platform
 * refresh cookie for a fresh access token after a full page reload and
 * rotates the cookie.
 */
export async function POST(request: NextRequest) {
  const presented = request.cookies.get(PLATFORM_REFRESH_COOKIE)?.value;
  if (!presented) {
    return NextResponse.json({ detail: "Not signed in." }, { status: 401 });
  }

  const origin = platformApiInternalOrigin();

  try {
    const { tokens, me } = await grace.rotate(`platform:${presented}`, async () => {
      const tokens = await platformRefreshTokens(origin, presented);
      const me = await platformMe(origin, tokens.access_token);
      return { tokens, me };
    });
    const response = NextResponse.json({
      accessToken: tokens.access_token,
      expiresIn: tokens.expires_in,
      me,
    });
    response.cookies.set(PLATFORM_REFRESH_COOKIE, tokens.refresh_token, {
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
      if (error.status === 401) {
        response.cookies.set(PLATFORM_REFRESH_COOKIE, "", { path: "/", maxAge: 0 });
      }
      return response;
    }
    return NextResponse.json({ detail: "The platform backend is unreachable." }, { status: 502 });
  }
}
