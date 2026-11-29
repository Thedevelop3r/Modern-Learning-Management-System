import { apiRequest } from "./http";
import type { MyExam } from "./types";

export function myExams(origin: string, accessToken: string): Promise<MyExam[]> {
  return apiRequest<MyExam[]>(origin, "/v1/me/exams", { accessToken });
}
