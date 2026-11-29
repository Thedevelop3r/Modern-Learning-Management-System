import { NextResponse } from "next/server";
import { FAKE_MAIL_COOKIE } from "@/lib/auth/cookies";

/** Signs out of a fake inbox (the token is stateless; clearing the cookie is enough). */
export async function POST() {
  const response = NextResponse.json({ ok: true });
  response.cookies.set(FAKE_MAIL_COOKIE, "", { path: "/", maxAge: 0 });
  return response;
}
