import { ApiError, apiRequest } from "./http";
import type { CheckInBody, CheckInResult, CheckinSession, CreateCheckinSessionBody } from "./types";

/**
 * Unlike every other PDF/PNG download in this app, the check-in QR
 * response carries its own one-time plaintext code and expiry as response
 * headers alongside the image bytes — `apiBlobRequest` only returns the
 * body, so this reads the response directly instead.
 */
export async function createCheckinSession(
  origin: string,
  accessToken: string,
  sectionId: string,
  body: CreateCheckinSessionBody,
): Promise<CheckinSession> {
  const response = await fetch(new URL(`/v1/sections/${sectionId}/checkin-sessions`, origin), {
    method: "POST",
    headers: {
      Accept: "image/png",
      "Content-Type": "application/json",
      Authorization: `Bearer ${accessToken}`,
    },
    body: JSON.stringify(body),
    cache: "no-store",
  });
  if (!response.ok) {
    throw new ApiError(response.status, undefined, `Request failed with status ${response.status}`);
  }
  const png = await response.blob();
  return {
    png,
    code: response.headers.get("x-checkin-code") ?? "",
    expiresAt: response.headers.get("x-checkin-expires-at") ?? "",
  };
}

export function checkIn(
  origin: string,
  accessToken: string,
  body: CheckInBody,
): Promise<CheckInResult> {
  return apiRequest<CheckInResult>(origin, "/v1/checkin", { method: "POST", accessToken, body });
}
