export const REFRESH_COOKIE = "mlms_refresh";
/** Platform staff's own refresh cookie — a separate auth domain. */
export const PLATFORM_REFRESH_COOKIE = "mlms_platform_refresh";
/**
 * A development fake inbox's session (`/fake-email`): its short-lived
 * access token itself, httpOnly, since fake inboxes have no refresh token.
 * Unrelated to every other session in this app.
 */
export const FAKE_MAIL_COOKIE = "mlms_fake_mail";
/** An admission-portal applicant's session (`/apply/*`): their access token, httpOnly. */
export const APPLICANT_COOKIE = "mlms_applicant";

/**
 * Whether a session cookie set in reply to `request` should be `Secure`:
 * only when the browser actually reached this app over HTTPS, directly or
 * through a TLS-terminating proxy (`X-Forwarded-Proto`). Not keyed on
 * NODE_ENV: a production build served over plain http (the Docker Compose
 * stack, opened at anything but `localhost`) would otherwise have every
 * session cookie dropped by the browser, so sign-in "succeeds" and then
 * middleware bounces each protected page back to the sign-in page.
 */
export function secureCookieFor(request: { headers: Headers; nextUrl: { protocol: string } }): boolean {
  const forwarded = request.headers.get("x-forwarded-proto")?.split(",")[0]?.trim().toLowerCase();
  if (forwarded) return forwarded === "https";
  return request.nextUrl.protocol === "https:";
}
