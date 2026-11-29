import { apiRequest } from "./http";
import type {
  AcceptApplicationBody,
  AdmissionsFunnel,
  AdmittedStudent,
  ApplicationDetail,
  ApplicationSummary,
  EntranceTestBody,
  EntranceTestScoreBody,
  MeritListEntry,
  ProgramFunnel,
  UpdateApplicationStatusBody,
} from "./types";

export function listApplications(
  origin: string,
  accessToken: string,
  query: { status?: string; programId?: string } = {},
): Promise<ApplicationSummary[]> {
  return apiRequest<ApplicationSummary[]>(origin, "/v1/applications", {
    accessToken,
    searchParams: { status: query.status, program_id: query.programId },
  });
}

export function getApplication(
  origin: string,
  accessToken: string,
  id: string,
): Promise<ApplicationDetail> {
  return apiRequest<ApplicationDetail>(origin, `/v1/applications/${id}`, { accessToken });
}

export function updateApplicationStatus(
  origin: string,
  accessToken: string,
  id: string,
  body: UpdateApplicationStatusBody,
): Promise<ApplicationDetail> {
  return apiRequest<ApplicationDetail>(origin, `/v1/applications/${id}/status`, {
    method: "PATCH",
    accessToken,
    body,
  });
}

export function scheduleEntranceTest(
  origin: string,
  accessToken: string,
  id: string,
  body: EntranceTestBody,
): Promise<ApplicationDetail> {
  return apiRequest<ApplicationDetail>(origin, `/v1/applications/${id}/entrance-test`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function recordEntranceTestScore(
  origin: string,
  accessToken: string,
  id: string,
  body: EntranceTestScoreBody,
): Promise<ApplicationDetail> {
  return apiRequest<ApplicationDetail>(origin, `/v1/applications/${id}/entrance-test/score`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function meritList(
  origin: string,
  accessToken: string,
  programId: string,
): Promise<MeritListEntry[]> {
  return apiRequest<MeritListEntry[]>(origin, "/v1/applications/merit-list", {
    accessToken,
    searchParams: { program_id: programId },
  });
}

export function admissionsFunnel(origin: string, accessToken: string): Promise<AdmissionsFunnel> {
  return apiRequest<AdmissionsFunnel>(origin, "/v1/applications/funnel", { accessToken });
}

export function admissionsFunnelByProgram(
  origin: string,
  accessToken: string,
): Promise<ProgramFunnel[]> {
  return apiRequest<ProgramFunnel[]>(origin, "/v1/applications/funnel/by-program", {
    accessToken,
  });
}

export function acceptApplication(
  origin: string,
  accessToken: string,
  id: string,
  body: AcceptApplicationBody,
): Promise<AdmittedStudent> {
  return apiRequest<AdmittedStudent>(origin, `/v1/applications/${id}/accept`, {
    method: "POST",
    accessToken,
    body,
  });
}
