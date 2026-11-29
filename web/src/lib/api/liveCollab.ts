import { apiRequest } from "./http";
import type {
  BreakoutAssignment,
  JoinRoomResponse,
  Poll,
  PollBody,
  SetBreakoutAssignmentsBody,
  Stroke,
  StrokeBody,
  VoteBody,
} from "./types";

// --- Whiteboard ---

export function listStrokes(origin: string, accessToken: string, sessionId: string): Promise<Stroke[]> {
  return apiRequest<Stroke[]>(origin, `/v1/live-sessions/${sessionId}/whiteboard`, { accessToken });
}

export function addStroke(
  origin: string,
  accessToken: string,
  sessionId: string,
  body: StrokeBody,
): Promise<Stroke> {
  return apiRequest<Stroke>(origin, `/v1/live-sessions/${sessionId}/whiteboard`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function clearWhiteboard(
  origin: string,
  accessToken: string,
  sessionId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${sessionId}/whiteboard`, {
    method: "DELETE",
    accessToken,
  });
}

// --- Polls ---

export function listPolls(origin: string, accessToken: string, sessionId: string): Promise<Poll[]> {
  return apiRequest<Poll[]>(origin, `/v1/live-sessions/${sessionId}/polls`, { accessToken });
}

export function createPoll(
  origin: string,
  accessToken: string,
  sessionId: string,
  body: PollBody,
): Promise<Poll> {
  return apiRequest<Poll>(origin, `/v1/live-sessions/${sessionId}/polls`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function closePoll(origin: string, accessToken: string, pollId: string): Promise<Poll> {
  return apiRequest<Poll>(origin, `/v1/polls/${pollId}/close`, { method: "POST", accessToken });
}

export function votePoll(
  origin: string,
  accessToken: string,
  pollId: string,
  body: VoteBody,
): Promise<Poll> {
  return apiRequest<Poll>(origin, `/v1/polls/${pollId}/vote`, { method: "POST", accessToken, body });
}

// --- Breakout rooms ---

export function listBreakoutAssignments(
  origin: string,
  accessToken: string,
  sessionId: string,
): Promise<BreakoutAssignment[]> {
  return apiRequest<BreakoutAssignment[]>(origin, `/v1/live-sessions/${sessionId}/breakout-rooms`, {
    accessToken,
  });
}

export function setBreakoutAssignments(
  origin: string,
  accessToken: string,
  sessionId: string,
  body: SetBreakoutAssignmentsBody,
): Promise<BreakoutAssignment[]> {
  return apiRequest<BreakoutAssignment[]>(origin, `/v1/live-sessions/${sessionId}/breakout-rooms`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function clearBreakoutAssignments(
  origin: string,
  accessToken: string,
  sessionId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/live-sessions/${sessionId}/breakout-rooms`, {
    method: "DELETE",
    accessToken,
  });
}

export function myBreakoutRoom(
  origin: string,
  accessToken: string,
  sessionId: string,
): Promise<number | null> {
  return apiRequest<number | null>(origin, `/v1/live-sessions/${sessionId}/breakout-rooms/mine`, {
    accessToken,
  });
}

export function joinBreakoutRoom(
  origin: string,
  accessToken: string,
  sessionId: string,
  roomNumber: number,
): Promise<JoinRoomResponse> {
  return apiRequest<JoinRoomResponse>(
    origin,
    `/v1/live-sessions/${sessionId}/breakout-rooms/${roomNumber}/join`,
    { method: "POST", accessToken },
  );
}
