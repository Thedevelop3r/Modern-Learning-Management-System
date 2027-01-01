import { apiBlobRequest, apiRequest, apiRequestWithHeaders } from "./http";
import type { AdmitStudentBody, AdmittedStudent, Student } from "./types";

export type StudentListPage = {
  items: Student[];
  total: number;
};

export type StudentFilters = {
  campus_id?: string;
  department_id?: string;
  program_id?: string;
  status?: string;
};

export function listStudents(origin: string, accessToken: string): Promise<Student[]> {
  return apiRequest<Student[]>(origin, "/v1/students", { accessToken });
}

export async function listStudentsPage(
  origin: string,
  accessToken: string,
  params: StudentFilters & { limit?: number; offset?: number } = {},
): Promise<StudentListPage> {
  const { data, headers } = await apiRequestWithHeaders<Student[]>(origin, "/v1/students", {
    accessToken,
    searchParams: {
      campus_id: params.campus_id,
      department_id: params.department_id,
      program_id: params.program_id,
      status: params.status,
      limit: params.limit !== undefined ? String(params.limit) : undefined,
      offset: params.offset !== undefined ? String(params.offset) : undefined,
    },
  });
  const totalHeader = headers.get("x-total-count");
  const total = totalHeader ? Number(totalHeader) : data.length;
  return { items: data, total: Number.isFinite(total) ? total : data.length };
}

export function exportStudentsCsv(
  origin: string,
  accessToken: string,
  filters: StudentFilters = {},
): Promise<Blob> {
  return apiBlobRequest(origin, "/v1/students/export", accessToken, {
    campus_id: filters.campus_id,
    department_id: filters.department_id,
    program_id: filters.program_id,
    status: filters.status,
  });
}

export function admitStudent(
  origin: string,
  accessToken: string,
  body: AdmitStudentBody,
): Promise<AdmittedStudent> {
  return apiRequest<AdmittedStudent>(origin, "/v1/students", { method: "POST", accessToken, body });
}
