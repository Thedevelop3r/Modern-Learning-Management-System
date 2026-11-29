import { apiRequest } from "./http";
import type { PeriodBody, TimetablePeriod } from "./types";

export function listPeriods(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<TimetablePeriod[]> {
  return apiRequest<TimetablePeriod[]>(origin, `/v1/sections/${sectionId}/timetable`, {
    accessToken,
  });
}

export function createPeriod(
  origin: string,
  accessToken: string,
  sectionId: string,
  body: PeriodBody,
): Promise<TimetablePeriod> {
  return apiRequest<TimetablePeriod>(origin, `/v1/sections/${sectionId}/timetable`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function deletePeriod(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/timetable/${id}`, { method: "DELETE", accessToken });
}
