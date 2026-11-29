import { apiRequest } from "./http";
import type { AddDomainBody, CustomDomain, UpdateDomainBody } from "./types";

export function listDomains(origin: string, accessToken: string): Promise<CustomDomain[]> {
  return apiRequest<CustomDomain[]>(origin, "/v1/domains", { accessToken });
}

export function addDomain(
  origin: string,
  accessToken: string,
  body: AddDomainBody,
): Promise<CustomDomain> {
  return apiRequest<CustomDomain>(origin, "/v1/domains", { method: "POST", accessToken, body });
}

export function verifyDomain(
  origin: string,
  accessToken: string,
  hostname: string,
): Promise<CustomDomain> {
  return apiRequest<CustomDomain>(origin, `/v1/domains/${encodeURIComponent(hostname)}/verify`, {
    method: "POST",
    accessToken,
  });
}

export function updateDomain(
  origin: string,
  accessToken: string,
  hostname: string,
  body: UpdateDomainBody,
): Promise<CustomDomain> {
  return apiRequest<CustomDomain>(origin, `/v1/domains/${encodeURIComponent(hostname)}`, {
    method: "PATCH",
    accessToken,
    body,
  });
}

export function deleteDomain(
  origin: string,
  accessToken: string,
  hostname: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/domains/${encodeURIComponent(hostname)}`, {
    method: "DELETE",
    accessToken,
  });
}
