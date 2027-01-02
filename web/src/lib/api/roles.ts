import { requestJson } from "@/lib/api/http";

export interface PermissionInfo {
  key: string;
  group: string;
  description: string;
}

export interface RoleInfo {
  key: string;
  name: string;
  system: boolean;
  permissions: string[];
}

export interface RoleBody {
  name: string;
  permissions: string[];
}

export function listPermissions(
  apiOrigin: string,
  accessToken: string,
): Promise<PermissionInfo[]> {
  return requestJson<PermissionInfo[]>(`${apiOrigin}/v1/permissions`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function listRoles(apiOrigin: string, accessToken: string): Promise<RoleInfo[]> {
  return requestJson<RoleInfo[]>(`${apiOrigin}/v1/roles`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function createRole(
  apiOrigin: string,
  accessToken: string,
  body: RoleBody,
): Promise<RoleInfo> {
  return requestJson<RoleInfo>(`${apiOrigin}/v1/roles`, {
    method: "POST",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify(body),
  });
}

export function updateRole(
  apiOrigin: string,
  accessToken: string,
  key: string,
  body: RoleBody,
): Promise<RoleInfo> {
  return requestJson<RoleInfo>(`${apiOrigin}/v1/roles/${encodeURIComponent(key)}`, {
    method: "PUT",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify(body),
  });
}

export function deleteRole(
  apiOrigin: string,
  accessToken: string,
  key: string,
): Promise<void> {
  return requestJson<void>(`${apiOrigin}/v1/roles/${encodeURIComponent(key)}`, {
    method: "DELETE",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}
