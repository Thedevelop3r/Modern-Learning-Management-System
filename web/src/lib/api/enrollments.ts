import { apiRequest } from "./http";
import type { EnrollmentWithSection } from "./types";

export function myEnrollments(
  origin: string,
  accessToken: string,
): Promise<EnrollmentWithSection[]> {
  return apiRequest<EnrollmentWithSection[]>(origin, "/v1/me/enrollments", { accessToken });
}

export interface AvailableSection {
  section_id: string;
  section_code: string;
  course_id: string;
  course_code: string;
  course_title: string;
  term_name: string;
  capacity: number | null;
  enrolled_count: number;
}

export interface StudentEnrollmentRequest {
  id: string;
  kind: "add" | "drop";
  section_id: string;
  section_code: string;
  course_code: string;
  course_title: string;
  term_name: string;
  reason: string;
  state: "pending" | "approved" | "rejected";
  review_note: string | null;
  created_at: string;
}

export function listAvailableSections(
  origin: string,
  accessToken: string,
): Promise<AvailableSection[]> {
  return apiRequest<AvailableSection[]>(origin, "/v1/me/available-sections", { accessToken });
}

export function myEnrollmentRequests(
  origin: string,
  accessToken: string,
): Promise<StudentEnrollmentRequest[]> {
  return apiRequest<StudentEnrollmentRequest[]>(origin, "/v1/me/enrollment-requests", {
    accessToken,
  });
}

export function createEnrollmentRequest(
  origin: string,
  accessToken: string,
  body: { kind: "add" | "drop"; section_id: string; reason: string },
): Promise<StudentEnrollmentRequest> {
  return apiRequest<StudentEnrollmentRequest>(origin, "/v1/me/enrollment-requests", {
    method: "POST",
    accessToken,
    body,
  });
}
