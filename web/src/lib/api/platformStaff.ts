import { apiRequest } from "./http";

export type PlatformStaffRole = "admin" | "support";
export type PlatformStaffStatus = "active" | "suspended";

export type PlatformStaffSummary = {
  id: string;
  email: string;
  display_name: string;
  role: PlatformStaffRole;
  status: PlatformStaffStatus;
  created_at: string;
};

export type CreatePlatformStaffBody = {
  email: string;
  display_name: string;
  role: PlatformStaffRole;
};

export type CreatedPlatformStaff = {
  id: string;
  email: string;
  display_name: string;
  role: PlatformStaffRole;
  temporary_password: string;
};

export function listPlatformStaff(
  origin: string,
  accessToken: string,
): Promise<PlatformStaffSummary[]> {
  return apiRequest<PlatformStaffSummary[]>(origin, "/v1/platform/staff", { accessToken });
}

export function invitePlatformStaff(
  origin: string,
  accessToken: string,
  body: CreatePlatformStaffBody,
): Promise<CreatedPlatformStaff> {
  return apiRequest<CreatedPlatformStaff>(origin, "/v1/platform/staff", {
    method: "POST",
    accessToken,
    body,
  });
}

export function setPlatformStaffStatus(
  origin: string,
  accessToken: string,
  id: string,
  status: PlatformStaffStatus,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/platform/staff/${id}`, {
    method: "PATCH",
    accessToken,
    body: { status },
  });
}
