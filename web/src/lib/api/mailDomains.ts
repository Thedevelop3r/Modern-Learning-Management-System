import { apiRequest } from "./http";
import type { AddMailDomainBody, MailDomain } from "./types";

export function getMailDomain(origin: string, accessToken: string): Promise<MailDomain> {
  return apiRequest<MailDomain>(origin, "/v1/mail-domain", { accessToken });
}

export function addMailDomain(
  origin: string,
  accessToken: string,
  body: AddMailDomainBody,
): Promise<MailDomain> {
  return apiRequest<MailDomain>(origin, "/v1/mail-domain", { method: "POST", accessToken, body });
}

export function verifyMailDomain(origin: string, accessToken: string): Promise<MailDomain> {
  return apiRequest<MailDomain>(origin, "/v1/mail-domain/verify", {
    method: "POST",
    accessToken,
  });
}

export function deleteMailDomain(origin: string, accessToken: string): Promise<void> {
  return apiRequest<void>(origin, "/v1/mail-domain", { method: "DELETE", accessToken });
}
