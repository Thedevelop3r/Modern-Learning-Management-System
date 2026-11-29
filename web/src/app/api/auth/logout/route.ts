import { NextResponse } from "next/server";
import { REFRESH_COOKIE } from "@/lib/auth/cookies";

/**
 * Clears the refresh cookie. There's no backend session-revoke call wired
 * up yet (sessions.rs's revoke endpoint isn't consumed here) — a known
 * gap, listed in PROGRESS.md.
 */
export async function POST() {
  const response = NextResponse.json({ ok: true });
  response.cookies.set(REFRESH_COOKIE, "", { path: "/", maxAge: 0 });
  return response;
}
