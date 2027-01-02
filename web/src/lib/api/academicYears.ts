import { apiRequest } from "./http";
import type { AcademicYear } from "./types";

export function listAcademicYears(origin: string, accessToken: string): Promise<AcademicYear[]> {
  return apiRequest<AcademicYear[]>(origin, "/v1/academic-years", { accessToken });
}

export interface AcademicYearRolloverResult {
  cloned_offerings: number;
  cloned_sections: number;
  cloned_timetable_periods: number;
  target_marked_current: boolean;
}

export function rolloverAcademicYear(
  origin: string,
  accessToken: string,
  body: {
    source_year_id: string;
    target_year_id: string;
    clone_offerings_and_sections?: boolean;
    clone_timetables?: boolean;
    set_target_as_current?: boolean;
  },
): Promise<AcademicYearRolloverResult> {
  return apiRequest<AcademicYearRolloverResult>(origin, "/v1/academic-years/rollover", {
    method: "POST",
    accessToken,
    body,
  });
}

