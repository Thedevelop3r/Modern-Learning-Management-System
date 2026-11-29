import { apiRequest } from "./http";
import type { CreateStaffBody, CreatedStaff, StaffMember } from "./types";

export function listStaff(origin: string, accessToken: string): Promise<StaffMember[]> {
  return apiRequest<StaffMember[]>(origin, "/v1/staff", { accessToken });
}

export function createStaff(
  origin: string,
  accessToken: string,
  body: CreateStaffBody,
): Promise<CreatedStaff> {
  return apiRequest<CreatedStaff>(origin, "/v1/staff", { method: "POST", accessToken, body });
}
