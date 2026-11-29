import { apiRequest } from "./http";
import type { GradeScale, GradeScaleBody } from "./types";

export function listGradeScales(origin: string, accessToken: string): Promise<GradeScale[]> {
  return apiRequest<GradeScale[]>(origin, "/v1/grade-scales", { accessToken });
}

export function createGradeScale(
  origin: string,
  accessToken: string,
  body: GradeScaleBody,
): Promise<GradeScale> {
  return apiRequest<GradeScale>(origin, "/v1/grade-scales", { method: "POST", accessToken, body });
}

export function deleteGradeScale(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/grade-scales/${id}`, { method: "DELETE", accessToken });
}
