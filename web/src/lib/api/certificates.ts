import { apiBlobRequest, apiRequest } from "./http";
import type {
  CertificateIssuance,
  CertificateTemplate,
  IssueCertificateBody,
  TemplateBody,
  TemplateUpdateBody,
} from "./types";

export function listTemplates(origin: string, accessToken: string): Promise<CertificateTemplate[]> {
  return apiRequest<CertificateTemplate[]>(origin, "/v1/certificate-templates", { accessToken });
}

export function createTemplate(
  origin: string,
  accessToken: string,
  body: TemplateBody,
): Promise<CertificateTemplate> {
  return apiRequest<CertificateTemplate>(origin, "/v1/certificate-templates", {
    method: "POST",
    accessToken,
    body,
  });
}

export function updateTemplate(
  origin: string,
  accessToken: string,
  id: string,
  body: TemplateUpdateBody,
): Promise<CertificateTemplate> {
  return apiRequest<CertificateTemplate>(origin, `/v1/certificate-templates/${id}`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function deleteTemplate(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/certificate-templates/${id}`, {
    method: "DELETE",
    accessToken,
  });
}

export function issueCertificate(
  origin: string,
  accessToken: string,
  studentId: string,
  body: IssueCertificateBody,
): Promise<CertificateIssuance> {
  return apiRequest<CertificateIssuance>(origin, `/v1/students/${studentId}/certificates`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function listStudentCertificates(
  origin: string,
  accessToken: string,
  studentId: string,
): Promise<CertificateIssuance[]> {
  return apiRequest<CertificateIssuance[]>(origin, `/v1/students/${studentId}/certificates`, {
    accessToken,
  });
}

export function myCertificates(origin: string, accessToken: string): Promise<CertificateIssuance[]> {
  return apiRequest<CertificateIssuance[]>(origin, "/v1/me/certificates", { accessToken });
}

export function studentCertificatePdf(
  origin: string,
  accessToken: string,
  studentId: string,
  certificateId: string,
): Promise<Blob> {
  return apiBlobRequest(
    origin,
    `/v1/students/${studentId}/certificates/${certificateId}/pdf`,
    accessToken,
  );
}

export function myCertificatePdf(
  origin: string,
  accessToken: string,
  certificateId: string,
): Promise<Blob> {
  return apiBlobRequest(origin, `/v1/me/certificates/${certificateId}/pdf`, accessToken);
}
