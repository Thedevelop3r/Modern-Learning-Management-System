import { apiRequest } from "./http";
import type { MyAssignment } from "./types";

export function myAssignments(origin: string, accessToken: string): Promise<MyAssignment[]> {
  return apiRequest<MyAssignment[]>(origin, "/v1/me/assignments", { accessToken });
}
