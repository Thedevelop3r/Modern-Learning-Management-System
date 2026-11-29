import { apiRequest } from "./http";
import type {
  CreateLeaveRequestBody,
  LeaveRequest,
  LeaveRequestState,
  RejectLeaveRequestBody,
} from "./types";

export function myLeaveRequests(origin: string, accessToken: string): Promise<LeaveRequest[]> {
  return apiRequest<LeaveRequest[]>(origin, "/v1/me/leave-requests", { accessToken });
}

export function createLeaveRequest(
  origin: string,
  accessToken: string,
  body: CreateLeaveRequestBody,
): Promise<LeaveRequest> {
  return apiRequest<LeaveRequest>(origin, "/v1/me/leave-requests", {
    method: "POST",
    accessToken,
    body,
  });
}

export function listLeaveRequests(
  origin: string,
  accessToken: string,
  state?: LeaveRequestState,
): Promise<LeaveRequest[]> {
  return apiRequest<LeaveRequest[]>(origin, "/v1/leave-requests", {
    accessToken,
    searchParams: { state },
  });
}

export function approveLeaveRequest(
  origin: string,
  accessToken: string,
  id: string,
): Promise<LeaveRequest> {
  return apiRequest<LeaveRequest>(origin, `/v1/leave-requests/${id}/approve`, {
    method: "POST",
    accessToken,
  });
}

export function rejectLeaveRequest(
  origin: string,
  accessToken: string,
  id: string,
  body: RejectLeaveRequestBody,
): Promise<LeaveRequest> {
  return apiRequest<LeaveRequest>(origin, `/v1/leave-requests/${id}/reject`, {
    method: "POST",
    accessToken,
    body,
  });
}
