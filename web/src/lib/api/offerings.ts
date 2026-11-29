import { apiRequest } from "./http";
import type { Offering, OfferingBody } from "./types";

export function listOfferings(
  origin: string,
  accessToken: string,
  query?: { termId?: string; courseId?: string },
): Promise<Offering[]> {
  return apiRequest<Offering[]>(origin, "/v1/offerings", {
    accessToken,
    searchParams: { term_id: query?.termId, course_id: query?.courseId },
  });
}

export function createOffering(
  origin: string,
  accessToken: string,
  body: OfferingBody,
): Promise<Offering> {
  return apiRequest<Offering>(origin, "/v1/offerings", { method: "POST", accessToken, body });
}

export function deleteOffering(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/offerings/${id}`, { method: "DELETE", accessToken });
}
