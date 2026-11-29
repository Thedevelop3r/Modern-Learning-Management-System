import { NextRequest, NextResponse } from "next/server";
import { platformLogin, platformMe } from "@/lib/api/platformAuth";
import { ApiError } from "@/lib/api/http";
import { PLATFORM_REFRESH_COOKIE, secureCookieFor } from "@/lib/auth/cookies";
import { platformApiInternalOrigin } from "@/lib/platformApi";

/**
 * BFF login for the platform-staff auth domain —
 * same shape as `api/auth/login`, a separate cookie, talking to
 * `platform-api`'s fixed origin instead of a tenant-resolved one.
 */
export async function POST(request: NextRequest) {
  const body = await request.json().catch(() => null);
  if (!body || typeof body.email !== "string" || typeof body.password !== "string") {
    return NextResponse.json({ detail: "email and password are required" }, { status: 422 });
  }

  const origin = platformApiInternalOrigin();

  try {
    const result = await platformLogin(origin, body.email, body.password);
    const me = await platformMe(origin, result.access_token);
    const response = NextResponse.json({
      accessToken: result.access_token,
      expiresIn: result.expires_in,
      me,
    });
    response.cookies.set(PLATFORM_REFRESH_COOKIE, result.refresh_token, {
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
    return NextResponse.json({ detail: "The platform backend is unreachable." }, { status: 502 });
  }
}
