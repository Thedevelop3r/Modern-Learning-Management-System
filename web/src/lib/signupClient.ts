"use client";

import { apiRequest } from "@/lib/api/http";
import type {
  OrganizationStatus,
  SignupRequest,
  SignupResponse,
  SlugAvailability,
} from "@/lib/api/signup";

/**
 * Browser-side calls to this app's own `/api/signup/*` routes, which
 * forward to `platform-api` (see `lib/api/signup.ts` for why the browser
 * doesn't call it directly). Errors arrive as `ApiError` with the
 * backend's own message, the same as every other API call in this app.
 */
function selfOrigin(): string {
  return window.location.origin;
}

export function submitSignup(body: SignupRequest): Promise<SignupResponse> {
  return apiRequest<SignupResponse>(selfOrigin(), "/api/signup", { method: "POST", body });
}

export function confirmSignup(token: string): Promise<SignupResponse> {
  return apiRequest<SignupResponse>(selfOrigin(), "/api/signup/verify", {
    method: "POST",
    body: { token },
  });
}

export function requestNewSignupLink(slug: string, email: string): Promise<void> {
  return apiRequest<void>(selfOrigin(), "/api/signup/resend", {
    method: "POST",
    body: { slug, email },
  });
}

export function fetchSignupStatus(slug: string): Promise<OrganizationStatus> {
  return apiRequest<OrganizationStatus>(
    selfOrigin(),
    `/api/signup/status/${encodeURIComponent(slug)}`,
  );
}

export function checkSlug(slug: string): Promise<SlugAvailability> {
  return apiRequest<SlugAvailability>(selfOrigin(), "/api/signup/slug-availability", {
    searchParams: { slug },
  });
}

/** Where a new organisation's people sign in: this app, pinned to that organisation. */
export function workspaceSignInPath(slug: string): string {
  return `/?tenant=${encodeURIComponent(slug)}`;
}
