import { NextRequest, NextResponse } from "next/server";
import { isProxiedFakeMailPath } from "@/lib/api/fakeMail";
import { FAKE_MAIL_COOKIE } from "@/lib/auth/cookies";
import { platformApiInternalOrigin } from "@/lib/platformApi";

type Context = { params: Promise<{ path: string[] }> };

/**
 * The signed-in fake inbox's own API calls (`/v1/fake-mail/{me,messages,
 * messages/{id},trash}`), with the session token from the httpOnly cookie.
 * Only those paths are forwarded. An expired session clears the cookie, so
 * `middleware.ts` sends the browser back to `/fake-email-signin`.
 */
async function forward(request: NextRequest, { params }: Context) {
  const path = (await params).path.join("/");
  if (!isProxiedFakeMailPath(path)) {
    return NextResponse.json({ detail: "Not found" }, { status: 404 });
  }
  const token = request.cookies.get(FAKE_MAIL_COOKIE)?.value;
  if (!token) {
    return NextResponse.json({ detail: "Sign in to your fake inbox first." }, { status: 401 });
  }

  const url = new URL(`/v1/fake-mail/${path}`, platformApiInternalOrigin());
  url.search = request.nextUrl.search;
  const hasBody = request.method === "POST" || request.method === "PATCH";
  let upstream: Response;
  try {
    upstream = await fetch(url, {
      method: request.method,
      headers: {
        Accept: "application/json",
        Authorization: `Bearer ${token}`,
        ...(hasBody ? { "Content-Type": "application/json" } : {}),
      },
      body: hasBody ? await request.text() : undefined,
      cache: "no-store",
    });
  } catch {
    return NextResponse.json({ detail: "The platform backend is unreachable." }, { status: 502 });
  }

  const response =
    upstream.status === 204
      ? new NextResponse(null, { status: 204 })
      : new NextResponse(await upstream.text(), {
          status: upstream.status,
          headers: { "Content-Type": upstream.headers.get("Content-Type") ?? "application/json" },
        });
  if (upstream.status === 401) {
    response.cookies.set(FAKE_MAIL_COOKIE, "", { path: "/", maxAge: 0 });
  }
  return response;
}

export { forward as GET, forward as POST, forward as PATCH, forward as DELETE };
