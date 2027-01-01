import { apiBlobRequest, apiRequest } from "./http";
import type { CreateStaffBody, CreatedStaff, StaffMember } from "./types";

export type StaffFilters = {
  campus_id?: string;
  department_id?: string;
  status?: string;
};

export function listStaff(
  origin: string,
  accessToken: string,
  filters: StaffFilters = {},
): Promise<StaffMember[]> {
  return apiRequest<StaffMember[]>(origin, "/v1/staff", {
    accessToken,
    searchParams: {
      campus_id: filters.campus_id,
      department_id: filters.department_id,
      status: filters.status,
    },
  });
}

export function exportStaffCsv(
  origin: string,
  accessToken: string,
  filters: StaffFilters = {},
): Promise<Blob> {
  return apiBlobRequest(origin, "/v1/staff/export", accessToken, {
    campus_id: filters.campus_id,
    department_id: filters.department_id,
    status: filters.status,
  });
}

export function createStaff(
  origin: string,
  accessToken: string,
  body: CreateStaffBody,
): Promise<CreatedStaff> {
  return apiRequest<CreatedStaff>(origin, "/v1/staff", { method: "POST", accessToken, body });
}
