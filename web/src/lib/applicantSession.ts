import { NextRequest, NextResponse } from "next/server";
import type { ApplicantSession } from "@/lib/api/portal";
import { APPLICANT_COOKIE, secureCookieFor } from "@/lib/auth/cookies";

/** The browser gets the applicant; the token goes into the httpOnly session cookie. */
export function withApplicantSession(request: NextRequest, session: ApplicantSession): NextResponse {
  const response = NextResponse.json({ applicant: session.applicant });
  response.cookies.set(APPLICANT_COOKIE, session.access_token, {
    httpOnly: true,
    sameSite: "lax",
    secure: secureCookieFor(request),
    path: "/",
    maxAge: session.expires_in,
  });
  return response;
}
