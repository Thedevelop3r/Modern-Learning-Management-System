import { NextRequest, NextResponse } from "next/server";
import { fakeMailLogin } from "@/lib/api/fakeMail";
import { ApiError } from "@/lib/api/http";
import { FAKE_MAIL_COOKIE, secureCookieFor } from "@/lib/auth/cookies";
import { jsonBody } from "@/lib/platformRoute";
import { platformApiInternalOrigin } from "@/lib/platformApi";

/**
 * Signs in to a fake inbox. The access token goes into an httpOnly cookie
 * for `/api/fake-mail/proxy/*` to use; the browser only gets the mailbox.
 */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.address !== "string" || typeof body.password !== "string") {
    return NextResponse.json({ detail: "address and password are required" }, { status: 422 });
  }
  try {
    const session = await fakeMailLogin(platformApiInternalOrigin(), body.address, body.password);
    const response = NextResponse.json({ mailbox: session.mailbox });
    response.cookies.set(FAKE_MAIL_COOKIE, session.access_token, {
      httpOnly: true,
      sameSite: "lax",
      secure: secureCookieFor(request),
      path: "/",
      maxAge: session.expires_in,
    });
    return response;
  } catch (error) {
    if (error instanceof ApiError) {
      const detail =
        error.status === 401
          ? "That address and password don't match a fake inbox."
          : (error.problem?.detail ?? error.message);
      return NextResponse.json({ detail }, { status: error.status });
    }
    return NextResponse.json({ detail: "The platform backend is unreachable." }, { status: 502 });
  }
}
