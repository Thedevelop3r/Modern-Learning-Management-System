import { NextRequest, NextResponse } from "next/server";
import { TENANT_COOKIE } from "@/lib/tenant";
import { APPLICANT_COOKIE, FAKE_MAIL_COOKIE, PLATFORM_REFRESH_COOKIE, REFRESH_COOKIE } from "@/lib/auth/cookies";

const TENANT_PROTECTED_PREFIXES = ["/organization", "/students", "/staff", "/guardian", "/live"];
const PLATFORM_PROTECTED_PREFIX = "/provisioner";
/** The development fake inbox: its own session, unrelated to any other. */
const FAKE_MAIL_PROTECTED_PREFIX = "/fake-email";
/** An admission-portal applicant's own pages (the rest of `/apply` is public). */
const APPLICANT_PROTECTED_PREFIXES = ["/apply/dashboard", "/apply/new"];

function matchesPrefix(pathname: string, prefix: string): boolean {
  return pathname === prefix || pathname.startsWith(`${prefix}/`);
}

/**
 * Route protection + the §1.1 local-dev tenant workaround: a `?tenant=`
 * query param pins the dev tenant for the rest of the session via a
 * cookie, read server-side by the auth route handlers (lib/tenant.ts).
 *
 * `/provisioner` is its own auth domain: platform
 * staff, not a tenant user, so it's gated on its own cookie and redirects
 * to its own login page rather than the tenant landing page — the two
 * domains never share a session.
 *
 * This only checks for the *presence* of the relevant refresh cookie — it
 * can't validate it without an extra backend round trip from the edge
 * runtime on every request, so an expired/revoked cookie still reaches
 * the page and fails whatever real data call that page makes. Full
 * validation is a planned follow-up, not a silent gap.
 */
export function middleware(request: NextRequest) {
  const { pathname, searchParams } = request.nextUrl;
  let response: NextResponse | undefined;

  const tenantParam = searchParams.get("tenant");
  if (tenantParam) {
    response = NextResponse.next();
    response.cookies.set(TENANT_COOKIE, tenantParam, { path: "/", sameSite: "lax" });
  }

  if (APPLICANT_PROTECTED_PREFIXES.some((prefix) => matchesPrefix(pathname, prefix))) {
    if (!request.cookies.get(APPLICANT_COOKIE)?.value) {
      const url = request.nextUrl.clone();
      url.pathname = "/apply/signin";
      url.search = "";
      const redirect = NextResponse.redirect(url);
      if (tenantParam) redirect.cookies.set(TENANT_COOKIE, tenantParam, { path: "/", sameSite: "lax" });
      return redirect;
    }
    return response ?? NextResponse.next();
  }

  if (matchesPrefix(pathname, FAKE_MAIL_PROTECTED_PREFIX)) {
    if (!request.cookies.get(FAKE_MAIL_COOKIE)?.value) {
      const url = request.nextUrl.clone();
      url.pathname = "/fake-email-signin";
      url.search = "";
      return NextResponse.redirect(url);
    }
    return response ?? NextResponse.next();
  }

  if (matchesPrefix(pathname, PLATFORM_PROTECTED_PREFIX)) {
    if (!request.cookies.get(PLATFORM_REFRESH_COOKIE)?.value) {
      const url = request.nextUrl.clone();
      url.pathname = "/platform-login";
      url.searchParams.set("next", pathname);
      return NextResponse.redirect(url);
    }
    return response ?? NextResponse.next();
  }

  if (
    TENANT_PROTECTED_PREFIXES.some((prefix) => matchesPrefix(pathname, prefix)) &&
    !request.cookies.get(REFRESH_COOKIE)?.value
  ) {
    const url = request.nextUrl.clone();
    url.pathname = "/";
    url.searchParams.set("next", pathname);
    return NextResponse.redirect(url);
  }

  return response ?? NextResponse.next();
}

export const config = {
  matcher: ["/((?!_next/static|_next/image|favicon.ico|api/).*)"],
};
