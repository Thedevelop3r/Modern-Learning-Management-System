import { apiRequest } from "./http";
import type { AtRiskStudent } from "./types";

export function listAtRiskStudents(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<AtRiskStudent[]> {
  return apiRequest<AtRiskStudent[]>(origin, `/v1/sections/${sectionId}/at-risk-students`, {
    accessToken,
  });
}
