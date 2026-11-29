import { apiRequest } from "./http";
import type { Section, SectionBody } from "./types";

export function listSections(
  origin: string,
  accessToken: string,
  offeringId: string,
): Promise<Section[]> {
  return apiRequest<Section[]>(origin, `/v1/offerings/${offeringId}/sections`, { accessToken });
}

export function createSection(
  origin: string,
  accessToken: string,
  offeringId: string,
  body: SectionBody,
): Promise<Section> {
  return apiRequest<Section>(origin, `/v1/offerings/${offeringId}/sections`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteSection(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/sections/${id}`, { method: "DELETE", accessToken });
}
