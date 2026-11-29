import { apiRequest } from "./http";
import type { AcademicYear } from "./types";

export function listAcademicYears(origin: string, accessToken: string): Promise<AcademicYear[]> {
  return apiRequest<AcademicYear[]>(origin, "/v1/academic-years", { accessToken });
}
