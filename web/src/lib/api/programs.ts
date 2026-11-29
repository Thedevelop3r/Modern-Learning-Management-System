import { apiRequest } from "./http";
import type { Program, ProgramBody } from "./types";

export function listPrograms(origin: string, accessToken: string): Promise<Program[]> {
  return apiRequest<Program[]>(origin, "/v1/programs", { accessToken });
}

export function createProgram(
  origin: string,
  accessToken: string,
  body: ProgramBody,
): Promise<Program> {
  return apiRequest<Program>(origin, "/v1/programs", { method: "POST", accessToken, body });
}

export function deleteProgram(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/programs/${id}`, { method: "DELETE", accessToken });
}
