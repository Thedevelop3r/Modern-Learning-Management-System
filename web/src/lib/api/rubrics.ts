import { apiRequest } from "./http";
import type {
  CriterionScore,
  Rubric,
  RubricBody,
  RubricScoresBody,
  Submission,
} from "./types";

export function getRubric(
  origin: string,
  accessToken: string,
  assignmentId: string,
): Promise<Rubric | null> {
  return apiRequest<Rubric | null>(origin, `/v1/assignments/${assignmentId}/rubric`, {
    accessToken,
  });
}

export function putRubric(
  origin: string,
  accessToken: string,
  assignmentId: string,
  body: RubricBody,
): Promise<Rubric> {
  return apiRequest<Rubric>(origin, `/v1/assignments/${assignmentId}/rubric`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function deleteRubric(
  origin: string,
  accessToken: string,
  assignmentId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/assignments/${assignmentId}/rubric`, {
    method: "DELETE",
    accessToken,
  });
}

export function getRubricScores(
  origin: string,
  accessToken: string,
  submissionId: string,
): Promise<CriterionScore[]> {
  return apiRequest<CriterionScore[]>(origin, `/v1/submissions/${submissionId}/rubric-scores`, {
    accessToken,
  });
}

export function putRubricScores(
  origin: string,
  accessToken: string,
  submissionId: string,
  body: RubricScoresBody,
): Promise<Submission> {
  return apiRequest<Submission>(origin, `/v1/submissions/${submissionId}/rubric-scores`, {
    method: "PUT",
    accessToken,
    body,
  });
}
