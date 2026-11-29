import { apiRequest } from "./http";
import type { AdmitStudentBody, AdmittedStudent, Student } from "./types";

export function listStudents(origin: string, accessToken: string): Promise<Student[]> {
  return apiRequest<Student[]>(origin, "/v1/students", { accessToken });
}

export function admitStudent(
  origin: string,
  accessToken: string,
  body: AdmitStudentBody,
): Promise<AdmittedStudent> {
  return apiRequest<AdmittedStudent>(origin, "/v1/students", { method: "POST", accessToken, body });
}
