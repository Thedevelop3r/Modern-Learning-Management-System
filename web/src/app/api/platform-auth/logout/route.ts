import { NextResponse } from "next/server";
import { PLATFORM_REFRESH_COOKIE } from "@/lib/auth/cookies";

/**
 * Clears the platform-staff refresh cookie. Same gap as `api/auth/logout`:
 * no backend session-revoke call wired up yet.
 */
export async function POST() {
  const response = NextResponse.json({ ok: true });
  response.cookies.set(PLATFORM_REFRESH_COOKIE, "", { path: "/", maxAge: 0 });
  return response;
}
