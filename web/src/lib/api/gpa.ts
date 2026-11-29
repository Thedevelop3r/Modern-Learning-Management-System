import { apiBlobRequest, apiRequest } from "./http";
import type { GpaSummary } from "./types";

export function myGpa(origin: string, accessToken: string): Promise<GpaSummary> {
  return apiRequest<GpaSummary>(origin, "/v1/me/gpa", { accessToken });
}

export function myTranscript(origin: string, accessToken: string): Promise<Blob> {
  return apiBlobRequest(origin, "/v1/me/transcript", accessToken);
}
