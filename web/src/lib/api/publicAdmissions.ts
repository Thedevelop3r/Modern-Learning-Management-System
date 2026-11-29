import { apiRequest } from "./http";
import type { Program, SubmitApplicationBody, SubmittedApplication } from "./types";

/**
 * The public, no-account admissions endpoints —
 * `/v1/public/*`, resolved by the same per-tenant `Host` header as every
 * other call (`lib/tenant.ts`), but never carries an access token.
 * Document upload (`POST .../documents`, a presigned-URL flow) isn't
 * wired up yet — logged in PROGRESS.md as a real gap, not silently
 * dropped.
 */
export function publicPrograms(origin: string): Promise<Program[]> {
  return apiRequest<Program[]>(origin, "/v1/public/programs");
}

export function submitApplication(
  origin: string,
  body: SubmitApplicationBody,
): Promise<SubmittedApplication> {
  return apiRequest<SubmittedApplication>(origin, "/v1/public/applications", {
    method: "POST",
    body,
  });
}
