import { NextResponse } from "next/server";
import { APPLICANT_COOKIE } from "@/lib/auth/cookies";

/** Signs an applicant out of this browser. */
export async function POST() {
  const response = NextResponse.json({ ok: true });
  response.cookies.set(APPLICANT_COOKIE, "", { path: "/", maxAge: 0 });
  return response;
}
