import { apiRequest } from "./http";
import type { EnrollmentWithSection } from "./types";

export function myEnrollments(origin: string, accessToken: string): Promise<EnrollmentWithSection[]> {
  return apiRequest<EnrollmentWithSection[]>(origin, "/v1/me/enrollments", { accessToken });
}
