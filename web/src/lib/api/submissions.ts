import { ApiError, apiRequest } from "./http";
import type { GradeBody, Submission } from "./types";

export type GradeImportRow = {
  line: number;
  student_id: string;
  display_name: string | null;
  score: number | null;
  error: string | null;
};

export type GradeImportReport = {
  dry_run: boolean;
  applied: boolean;
  valid_count: number;
  error_count: number;
  rows: GradeImportRow[];
};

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

export async function importGradesCsv(
  origin: string,
  accessToken: string,
  assignmentId: string,
  csv: string,
  dryRun: boolean,
): Promise<GradeImportReport> {
  const url = new URL(`/v1/assignments/${assignmentId}/grades/import`, origin);
  if (dryRun) {
    url.searchParams.set("dry_run", "true");
  }
  const response = await fetch(url, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${accessToken}`,
      "Content-Type": "text/csv; charset=utf-8",
    },
    body: csv,
    cache: "no-store",
  });
  if (!response.ok) {
    let detail: string | undefined;
    try {
      const problem = (await response.json()) as { detail?: string; title?: string };
      detail = problem.detail ?? problem.title;
    } catch {
      // Ignore non-JSON error bodies.
    }
    throw new ApiError(
      response.status,
      detail,
      detail ?? `Request failed with status ${response.status}`,
    );
  }
  return (await response.json()) as GradeImportReport;
}
