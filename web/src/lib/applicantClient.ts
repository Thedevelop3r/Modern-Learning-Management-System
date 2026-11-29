"use client";

import { apiRequest } from "@/lib/api/http";
import type {
  Applicant,
  ApplicantSignupBody,
  ApplicantSignupResponse,
  ApplyBody,
  MyApplication,
  MyApplicationDetail,
  PublicPortal,
} from "@/lib/api/portal";

/**
 * Browser-side calls for the admission portal, all through this app's own
 * `/api/applicant/*` routes: the organisation comes from the tenant cookie
 * (`?tenant=` pins it) and the session token stays httpOnly.
 */
function self(): string {
  return window.location.origin;
}

export const getPortal = () => apiRequest<PublicPortal>(self(), "/api/applicant/portal");

export const signUpApplicant = (body: ApplicantSignupBody) =>
  apiRequest<ApplicantSignupResponse>(self(), "/api/applicant/signup", { method: "POST", body });

export const verifyApplicant = (email: string, code: string) =>
  apiRequest<{ applicant: Applicant }>(self(), "/api/applicant/verify", {
    method: "POST",
    body: { email, code },
  });

export const signInApplicant = (email: string, password: string) =>
  apiRequest<{ applicant: Applicant }>(self(), "/api/applicant/login", {
    method: "POST",
    body: { email, password },
  });

export const signOutApplicant = () => apiRequest<void>(self(), "/api/applicant/logout", { method: "POST" });

export const resendCode = (email: string, purpose: "verify" | "reset" = "verify") =>
  apiRequest<void>(self(), "/api/applicant/action/resend-code", { method: "POST", body: { email, purpose } });

export const forgotPassword = (email: string) =>
  apiRequest<void>(self(), "/api/applicant/action/forgot-password", { method: "POST", body: { email } });

export const resetPassword = (email: string, code: string, newPassword: string) =>
  apiRequest<void>(self(), "/api/applicant/action/reset-password", {
    method: "POST",
    body: { email, code, new_password: newPassword },
  });

const PROXY = "/api/applicant/proxy";

export const applicantMe = () => apiRequest<Applicant>(self(), `${PROXY}/me`);

export const myApplications = () => apiRequest<MyApplication[]>(self(), `${PROXY}/applications`);

export const myApplication = (id: string) => apiRequest<MyApplicationDetail>(self(), `${PROXY}/applications/${id}`);

export const submitApplication = (body: ApplyBody) =>
  apiRequest<MyApplicationDetail>(self(), `${PROXY}/applications`, { method: "POST", body });

export const withdrawApplication = (id: string) =>
  apiRequest<MyApplicationDetail>(self(), `${PROXY}/applications/${id}/withdraw`, { method: "POST", body: {} });

export const requestDocumentUpload = (id: string, file: File) =>
  apiRequest<{ document_id: string; upload_url: string; expires_in: number }>(
    self(),
    `${PROXY}/applications/${id}/documents`,
    {
      method: "POST",
      body: { file_name: file.name, content_type: file.type || "application/octet-stream", file_size: file.size },
    },
  );
