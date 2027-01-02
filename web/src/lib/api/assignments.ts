import { apiRequest } from "./http";
import type { MyAssignment, Submission } from "./types";

export function myAssignments(origin: string, accessToken: string): Promise<MyAssignment[]> {
  return apiRequest<MyAssignment[]>(origin, "/v1/me/assignments", { accessToken });
}

export function getMySubmission(
  origin: string,
  accessToken: string,
  assignmentId: string,
): Promise<Submission | null> {
  return apiRequest<Submission | null>(origin, `/v1/assignments/${assignmentId}/submissions/me`, {
    accessToken,
  });
}

export type SubmissionCreated = Submission & {
  upload_url: string | null;
};

export function putMySubmission(
  origin: string,
  accessToken: string,
  assignmentId: string,
  body: {
    text_response?: string;
    file_name?: string;
    content_type?: string;
    file_size?: number;
  },
): Promise<SubmissionCreated> {
  return apiRequest<SubmissionCreated>(origin, `/v1/assignments/${assignmentId}/submissions/me`, {
    method: "PUT",
    accessToken,
    body,
  });
}
