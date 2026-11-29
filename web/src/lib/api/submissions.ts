import { apiRequest } from "./http";
import type { GradeBody, Submission } from "./types";

export function listSubmissions(
  origin: string,
  accessToken: string,
  assignmentId: string,
): Promise<Submission[]> {
  return apiRequest<Submission[]>(origin, `/v1/assignments/${assignmentId}/submissions`, {
    accessToken,
  });
}

export function gradeSubmission(
  origin: string,
  accessToken: string,
  submissionId: string,
  body: GradeBody,
): Promise<Submission> {
  return apiRequest<Submission>(origin, `/v1/submissions/${submissionId}/grade`, {
    method: "PATCH",
    accessToken,
    body,
  });
}
