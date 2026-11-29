import { apiBlobRequest, apiRequest } from "./http";
import type { GpaSummary, GuardianAnnouncement, GuardianAttendanceRecord, Invoice, Student } from "./types";

/** Students linked to the signed-in guardian — empty for any other account. */
export function myGuardianStudents(origin: string, accessToken: string): Promise<Student[]> {
  return apiRequest<Student[]>(origin, "/v1/me/students", { accessToken });
}

export function guardianStudentAttendance(
  origin: string,
  accessToken: string,
  studentId: string,
): Promise<GuardianAttendanceRecord[]> {
  return apiRequest<GuardianAttendanceRecord[]>(
    origin,
    `/v1/guardian/students/${studentId}/attendance`,
    { accessToken },
  );
}

export function guardianStudentGpa(
  origin: string,
  accessToken: string,
  studentId: string,
): Promise<GpaSummary> {
  return apiRequest<GpaSummary>(origin, `/v1/guardian/students/${studentId}/gpa`, { accessToken });
}

export function guardianStudentAnnouncements(
  origin: string,
  accessToken: string,
  studentId: string,
): Promise<GuardianAnnouncement[]> {
  return apiRequest<GuardianAnnouncement[]>(
    origin,
    `/v1/guardian/students/${studentId}/announcements`,
    { accessToken },
  );
}

export function guardianStudentInvoices(
  origin: string,
  accessToken: string,
  studentId: string,
): Promise<Invoice[]> {
  return apiRequest<Invoice[]>(origin, `/v1/guardian/students/${studentId}/invoices`, { accessToken });
}

export function guardianStudentReportCard(
  origin: string,
  accessToken: string,
  studentId: string,
  termId: string,
): Promise<Blob> {
  return apiBlobRequest(origin, `/v1/guardian/students/${studentId}/report-card/${termId}`, accessToken);
}

export function guardianStudentTranscript(
  origin: string,
  accessToken: string,
  studentId: string,
): Promise<Blob> {
  return apiBlobRequest(origin, `/v1/guardian/students/${studentId}/transcript`, accessToken);
}
