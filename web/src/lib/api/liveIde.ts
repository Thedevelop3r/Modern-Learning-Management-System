import { apiRequest } from "./http";
import type { IdeDocument, IdeDocumentBody } from "./types";

export function getIdeDocument(origin: string, accessToken: string, sessionId: string): Promise<IdeDocument> {
  return apiRequest<IdeDocument>(origin, `/v1/live-sessions/${sessionId}/ide`, { accessToken });
}

/** Host/co-host only — saves without running. */
export function saveIdeDocument(
  origin: string,
  accessToken: string,
  sessionId: string,
  body: IdeDocumentBody,
): Promise<IdeDocument> {
  return apiRequest<IdeDocument>(origin, `/v1/live-sessions/${sessionId}/ide`, {
    method: "PUT",
    accessToken,
    body,
  });
}

/** Host/co-host only — saves and executes against the sandboxed runner. */
export function runIdeDocument(
  origin: string,
  accessToken: string,
  sessionId: string,
  body: IdeDocumentBody,
): Promise<IdeDocument> {
  return apiRequest<IdeDocument>(origin, `/v1/live-sessions/${sessionId}/ide/run`, {
    method: "POST",
    accessToken,
    body,
  });
}
