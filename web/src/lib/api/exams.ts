import { apiBlobRequest, apiRequest } from "./http";
import type { MyExam } from "./types";

export function myExams(origin: string, accessToken: string): Promise<MyExam[]> {
  return apiRequest<MyExam[]>(origin, "/v1/me/exams", { accessToken });
}

export function myExamHistory(origin: string, accessToken: string): Promise<MyExam[]> {
  return apiRequest<MyExam[]>(origin, "/v1/me/exams/history", { accessToken });
}

export function myExamAdmitCard(origin: string, accessToken: string): Promise<Blob> {
  return apiBlobRequest(origin, "/v1/me/exams/admit-card", accessToken);
}
