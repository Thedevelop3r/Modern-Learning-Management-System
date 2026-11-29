import { apiRequest } from "./http";
import type {
  AddSupportNoteBody,
  ImpersonateOrganizationBody,
  ImpersonationToken,
  PlatformOrganizationDetail,
  PlatformOrganizationSummary,
  PlatformOrganizationUsage,
  SupportNote,
  SuspendOrganizationBody,
} from "./types";

export function listOrganizations(
  origin: string,
  accessToken: string,
  query: { status?: string; q?: string } = {},
): Promise<PlatformOrganizationSummary[]> {
  return apiRequest<PlatformOrganizationSummary[]>(origin, "/v1/platform/organizations", {
    accessToken,
    searchParams: { status: query.status, q: query.q },
  });
}

export function getOrganization(
  origin: string,
  accessToken: string,
  id: string,
): Promise<PlatformOrganizationDetail> {
  return apiRequest<PlatformOrganizationDetail>(origin, `/v1/platform/organizations/${id}`, {
    accessToken,
  });
}

export function getOrganizationUsage(
  origin: string,
  accessToken: string,
  id: string,
): Promise<PlatformOrganizationUsage> {
  return apiRequest<PlatformOrganizationUsage>(origin, `/v1/platform/organizations/${id}/usage`, {
    accessToken,
  });
}

export function suspendOrganization(
  origin: string,
  accessToken: string,
  id: string,
  body: SuspendOrganizationBody,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/platform/organizations/${id}/suspend`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function reactivateOrganization(
  origin: string,
  accessToken: string,
  id: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/platform/organizations/${id}/reactivate`, {
    method: "POST",
    accessToken,
  });
}

export function impersonateOrganizationUser(
  origin: string,
  accessToken: string,
  id: string,
  body: ImpersonateOrganizationBody,
): Promise<ImpersonationToken> {
  return apiRequest<ImpersonationToken>(origin, `/v1/platform/organizations/${id}/impersonate`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function listSupportNotes(
  origin: string,
  accessToken: string,
  id: string,
): Promise<SupportNote[]> {
  return apiRequest<SupportNote[]>(origin, `/v1/platform/organizations/${id}/support-notes`, {
    accessToken,
  });
}

export function addSupportNote(
  origin: string,
  accessToken: string,
  id: string,
  body: AddSupportNoteBody,
): Promise<SupportNote> {
  return apiRequest<SupportNote>(origin, `/v1/platform/organizations/${id}/support-notes`, {
    method: "POST",
    accessToken,
    body,
  });
}
