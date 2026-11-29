import { NextRequest, NextResponse } from "next/server";
import { isProxiedApplicantPath } from "@/lib/api/portal";
import { APPLICANT_COOKIE } from "@/lib/auth/cookies";
import { tenantTarget } from "@/lib/tenantRoute";

type Context = { params: Promise<{ path: string[] }> };

/**
 * A signed-in applicant's own API calls (`/v1/applicant/{me,applications,…}`),
 * with the session token from the httpOnly cookie and the organisation in
 * X-Forwarded-Host. Only those paths are forwarded. An expired session
 * clears the cookie, so `middleware.ts` sends the browser to `/apply/signin`.
 */
async function forward(request: NextRequest, { params }: Context) {
  const path = (await params).path.join("/");
  if (!isProxiedApplicantPath(path)) {
    return NextResponse.json({ detail: "Not found" }, { status: 404 });
  }
  const token = request.cookies.get(APPLICANT_COOKIE)?.value;
  if (!token) {
    return NextResponse.json({ detail: "Sign in to continue." }, { status: 401 });
  }
  const { origin, headers } = tenantTarget(request);
  const url = new URL(`/v1/applicant/${path}`, origin);
  url.search = request.nextUrl.search;
  const hasBody = request.method === "POST";
  let upstream: Response;
  try {
    upstream = await fetch(url, {
      method: request.method,
      headers: {
        ...headers,
        Accept: "application/json",
        Authorization: `Bearer ${token}`,
        ...(hasBody ? { "Content-Type": "application/json" } : {}),
      },
      body: hasBody ? await request.text() : undefined,
      cache: "no-store",
    });
  } catch {
    return NextResponse.json({ detail: "The backend is unreachable." }, { status: 502 });
  }
  const response =
    upstream.status === 204
      ? new NextResponse(null, { status: 204 })
      : new NextResponse(await upstream.text(), {
          status: upstream.status,
          headers: { "Content-Type": upstream.headers.get("Content-Type") ?? "application/json" },
        });
  if (upstream.status === 401) {
    response.cookies.set(APPLICANT_COOKIE, "", { path: "/", maxAge: 0 });
  }
  return response;
}

export { forward as GET, forward as POST };
