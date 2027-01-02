import { apiBlobRequest } from "./http";

export function studentReportCard(
  origin: string,
  accessToken: string,
  studentId: string,
  termId: string,
): Promise<Blob> {
  return apiBlobRequest(origin, `/v1/students/${studentId}/report-card/${termId}`, accessToken);
}

export function studentTranscript(
  origin: string,
  accessToken: string,
  studentId: string,
): Promise<Blob> {
  return apiBlobRequest(origin, `/v1/students/${studentId}/transcript`, accessToken);
}

export function myReportCard(
  origin: string,
  accessToken: string,
  termId: string,
): Promise<Blob> {
  return apiBlobRequest(origin, `/v1/me/report-card/${termId}`, accessToken);
}

