import { apiRequest, apiRequestWithHeaders } from "./http";
import type { AdmitStudentBody, AdmittedStudent, Student } from "./types";

export type StudentListPage = {
  items: Student[];
  total: number;
};

export function listStudents(origin: string, accessToken: string): Promise<Student[]> {
  return apiRequest<Student[]>(origin, "/v1/students", { accessToken });
}

export async function listStudentsPage(
  origin: string,
  accessToken: string,
  params: { limit?: number; offset?: number } = {},
): Promise<StudentListPage> {
  const { data, headers } = await apiRequestWithHeaders<Student[]>(origin, "/v1/students", {
    accessToken,
    searchParams: {
      limit: params.limit !== undefined ? String(params.limit) : undefined,
      offset: params.offset !== undefined ? String(params.offset) : undefined,
    },
  });
  const totalHeader = headers.get("x-total-count");
  const total = totalHeader ? Number(totalHeader) : data.length;
  return { items: data, total: Number.isFinite(total) ? total : data.length };
}

export function admitStudent(
  origin: string,
  accessToken: string,
  body: AdmitStudentBody,
): Promise<AdmittedStudent> {
  return apiRequest<AdmittedStudent>(origin, "/v1/students", { method: "POST", accessToken, body });
}
