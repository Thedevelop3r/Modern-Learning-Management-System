import { apiRequest } from "./http";
import type {
  AddCohostBody,
  JoinLiveSessionOutcome,
  JoinRoomResponse,
  LiveSession,
  LiveSessionBody,
  LiveSessionCohost,
  LiveSessionWithSection,
  WaitingParticipant,
} from "./types";

export function listLiveSessions(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<LiveSession[]> {
  return apiRequest<LiveSession[]>(origin, `/v1/sections/${sectionId}/live-sessions`, {
    accessToken,
  });
}

export function getLiveSession(origin: string, accessToken: string, id: string): Promise<LiveSession> {
  return apiRequest<LiveSession>(origin, `/v1/live-sessions/${id}`, { accessToken });
}

export function createLiveSession(
  origin: string,
  accessToken: string,
  sectionId: string,
  body: LiveSessionBody,
): Promise<LiveSession> {
  return apiRequest<LiveSession>(origin, `/v1/sections/${sectionId}/live-sessions`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function updateLiveSession(
  origin: string,
  accessToken: string,
  id: string,
  body: LiveSessionBody,
): Promise<LiveSession> {
  return apiRequest<LiveSession>(origin, `/v1/live-sessions/${id}`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function deleteLiveSession(
  origin: string,
  accessToken: string,
  id: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${id}`, { method: "DELETE", accessToken });
}

export function myLiveSessions(
  origin: string,
  accessToken: string,
): Promise<LiveSessionWithSection[]> {
  return apiRequest<LiveSessionWithSection[]>(origin, "/v1/me/live-sessions", { accessToken });
}

/**
 * `POST .../join` returns `200` with the room's connection details, or
 * `202` while waiting in the lobby for a host/co-host to admit the caller
 * (`live_sessions.rs`'s own `JoinOutcome`) — both are a successful
 * `fetch`, so the two shapes are told apart by whether `status` (the
 * pending marker) is present rather than by the HTTP status code alone.
 */
export async function joinLiveSession(
  origin: string,
  accessToken: string,
  id: string,
): Promise<JoinLiveSessionOutcome> {
  const result = await apiRequest<JoinRoomResponse | { status: "pending" }>(
    origin,
    `/v1/live-sessions/${id}/join`,
    { method: "POST", accessToken },
  );
  if ("status" in result && result.status === "pending") {
    return { kind: "pending" };
  }
  return { kind: "ready", room: result as JoinRoomResponse };
}

export function listCohosts(
  origin: string,
  accessToken: string,
  id: string,
): Promise<LiveSessionCohost[]> {
  return apiRequest<LiveSessionCohost[]>(origin, `/v1/live-sessions/${id}/cohosts`, {
    accessToken,
  });
}

export function addCohost(
  origin: string,
  accessToken: string,
  id: string,
  body: AddCohostBody,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${id}/cohosts`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function removeCohost(
  origin: string,
  accessToken: string,
  id: string,
  userId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${id}/cohosts/${userId}`, {
    method: "DELETE",
    accessToken,
  });
}

export function listWaiting(
  origin: string,
  accessToken: string,
  id: string,
): Promise<WaitingParticipant[]> {
  return apiRequest<WaitingParticipant[]>(origin, `/v1/live-sessions/${id}/waiting`, {
    accessToken,
  });
}

export function admitWaiting(
  origin: string,
  accessToken: string,
  id: string,
  userId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${id}/waiting/${userId}/admit`, {
    method: "POST",
    accessToken,
  });
}

export function denyWaiting(
  origin: string,
  accessToken: string,
  id: string,
  userId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${id}/waiting/${userId}/deny`, {
    method: "POST",
    accessToken,
  });
}

export interface LiveSessionRecording {
  session_id: string;
  status: "pending" | "recording" | "ready" | "failed";
  playback_url: string | null;
  duration_secs: number | null;
  error: string | null;
  started_at: string | null;
  completed_at: string | null;
}

export function getLiveSessionRecording(
  origin: string,
  accessToken: string,
  id: string,
): Promise<LiveSessionRecording> {
  return apiRequest<LiveSessionRecording>(origin, `/v1/live-sessions/${id}/recording`, {
    accessToken,
  });
}

export function deleteLiveSessionRecording(
  origin: string,
  accessToken: string,
  id: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${id}/recording`, {
    method: "DELETE",
    accessToken,
  });
}
