import { apiRequest } from "./http";
import type { NewFakeMailbox } from "./fakeMail";

/**
 * An organisation's admission portal and its applicant accounts
 * (docs/plans/0001-signup-admissions-mail.md §3.4–§6). Public and
 * applicant calls go through this app's own `/api/applicant/*` routes;
 * the staff editor calls `lms-api` directly with the signed-in user's token.
 */

export type FieldType = "text" | "textarea" | "number" | "date" | "select" | "checkbox";

export type FormField = {
  id: string;
  label: string;
  help_text: string | null;
  field_type: FieldType;
  options: string[] | null;
  required: boolean;
  program_id: string | null;
  position: number;
};

export type PortalAnnouncement = { id: string; title: string; body: string; created_at: string };

export type PortalContent = {
  headline: string | null;
  intro: string | null;
  requirements: string | null;
  contact_email: string | null;
  contact_phone: string | null;
  opens_on: string | null;
  closes_on: string | null;
};

export type PortalProgram = { id: string; code: string; name: string; department_id: string | null };

export type PublicPortal = PortalContent & {
  organization_name: string;
  organization_slug: string;
  accepting_applications: boolean;
  programs: PortalProgram[];
  form_fields: FormField[];
  announcements: PortalAnnouncement[];
  fake_email_available: boolean;
};

export type PortalSettings = PortalContent & {
  is_open: boolean;
  require_account: boolean;
  accepting_applications: boolean;
  updated_at: string;
};

export type PortalSettingsBody = PortalContent & { is_open: boolean; require_account: boolean };

export type FieldBody = {
  label: string;
  help_text?: string | null;
  field_type?: FieldType;
  options?: string[] | null;
  required: boolean;
  program_id?: string | null;
  position?: number;
};

export type MailTemplate = {
  kind: string;
  subject: string;
  body: string;
  customised: boolean;
  default_subject: string;
  default_body: string;
};

export type MailTemplates = { templates: MailTemplate[]; placeholders: string[] };

export type Applicant = {
  id: string;
  email: string;
  display_name: string;
  uses_fake_email: boolean;
  email_verified: boolean;
  created_at: string;
};

export type ApplicantSignupBody = {
  display_name: string;
  email?: string;
  password?: string;
  use_fake_email?: boolean;
};

export type ApplicantSignupResponse = {
  applicant_id: string;
  email: string;
  verification_required: boolean;
  fake_mailbox?: NewFakeMailbox;
};

export type ApplicantSession = {
  access_token: string;
  token_type: string;
  expires_in: number;
  applicant: Applicant;
};

export type ApplicationStatus = "submitted" | "under_review" | "accepted" | "rejected" | "withdrawn";

export type MyApplication = {
  id: string;
  program_id: string;
  program_name: string;
  status: ApplicationStatus;
  first_name: string;
  last_name: string;
  submitted_at: string;
  decided_at: string | null;
  withdrawn_at: string | null;
  entrance_test_date: string | null;
  entrance_test_starts_at: string | null;
  entrance_test_ends_at: string | null;
  entrance_test_room: string | null;
  review_notes: string | null;
  /** Once accepted: the student's new LMS address, also their sign-in. */
  lms_email: string | null;
};

export type MyApplicationDetail = MyApplication & {
  date_of_birth: string | null;
  phone: string | null;
  guardian_name: string | null;
  guardian_email: string | null;
  guardian_phone: string | null;
  answers: { label: string; value: string }[];
  documents: { id: string; file_name: string; file_size: number; uploaded_at: string }[];
};

export type ApplyBody = {
  program_id: string;
  first_name: string;
  last_name: string;
  date_of_birth?: string | null;
  phone?: string | null;
  guardian_name?: string | null;
  guardian_email?: string | null;
  guardian_phone?: string | null;
  answers: { field_id: string; value: string }[];
};

type Init = { headers?: Record<string, string> };

// ---- Public and applicant-account calls (server side, from the /api/applicant routes) ----

export function fetchPublicPortal(origin: string, init: Init = {}): Promise<PublicPortal> {
  return apiRequest<PublicPortal>(origin, "/v1/public/admission-portal", init);
}

export function applicantSignup(
  origin: string,
  body: ApplicantSignupBody,
  init: Init = {},
): Promise<ApplicantSignupResponse> {
  return apiRequest<ApplicantSignupResponse>(origin, "/v1/applicant/signup", {
    method: "POST",
    body,
    ...init,
  });
}

export function applicantVerify(origin: string, email: string, code: string, init: Init = {}) {
  return apiRequest<ApplicantSession>(origin, "/v1/applicant/verify", {
    method: "POST",
    body: { email, code },
    ...init,
  });
}

export function applicantLogin(origin: string, email: string, password: string, init: Init = {}) {
  return apiRequest<ApplicantSession>(origin, "/v1/applicant/login", {
    method: "POST",
    body: { email, password },
    ...init,
  });
}

/** Unauthenticated applicant actions the BFF forwards as-is. */
export const APPLICANT_PUBLIC_ACTIONS = ["resend-code", "forgot-password", "reset-password"] as const;

/** Paths under `/v1/applicant/` a signed-in applicant may reach through this app's proxy. */
export function isProxiedApplicantPath(path: string): boolean {
  return /^(me|applications(\/[0-9a-f-]{36}(\/(withdraw|documents))?)?)$/.test(path);
}

// ---- Staff editor (browser, with the signed-in user's access token) ----

export function getPortalSettings(origin: string, accessToken: string): Promise<PortalSettings> {
  return apiRequest<PortalSettings>(origin, "/v1/admission-portal", { accessToken });
}

export function savePortalSettings(
  origin: string,
  accessToken: string,
  body: PortalSettingsBody,
): Promise<PortalSettings> {
  return apiRequest<PortalSettings>(origin, "/v1/admission-portal", { method: "PUT", accessToken, body });
}

export function listFormFields(origin: string, accessToken: string): Promise<FormField[]> {
  return apiRequest<FormField[]>(origin, "/v1/admission-form-fields", { accessToken });
}

export function createFormField(origin: string, accessToken: string, body: FieldBody): Promise<FormField> {
  return apiRequest<FormField>(origin, "/v1/admission-form-fields", { method: "POST", accessToken, body });
}

export function updateFormField(
  origin: string,
  accessToken: string,
  id: string,
  body: FieldBody,
): Promise<FormField> {
  return apiRequest<FormField>(origin, `/v1/admission-form-fields/${id}`, {
    method: "PATCH",
    accessToken,
    body,
  });
}

export function deleteFormField(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/admission-form-fields/${id}`, { method: "DELETE", accessToken });
}

export function listPortalAnnouncements(origin: string, accessToken: string): Promise<PortalAnnouncement[]> {
  return apiRequest<PortalAnnouncement[]>(origin, "/v1/portal-announcements", { accessToken });
}

export function createPortalAnnouncement(
  origin: string,
  accessToken: string,
  body: { title: string; body: string },
): Promise<PortalAnnouncement> {
  return apiRequest<PortalAnnouncement>(origin, "/v1/portal-announcements", {
    method: "POST",
    accessToken,
    body,
  });
}

export function deletePortalAnnouncement(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/portal-announcements/${id}`, { method: "DELETE", accessToken });
}

export function listMailTemplates(origin: string, accessToken: string): Promise<MailTemplates> {
  return apiRequest<MailTemplates>(origin, "/v1/mail-templates", { accessToken });
}

export function saveMailTemplate(
  origin: string,
  accessToken: string,
  kind: string,
  body: { subject: string; body: string },
): Promise<MailTemplate> {
  return apiRequest<MailTemplate>(origin, `/v1/mail-templates/${kind}`, { method: "PUT", accessToken, body });
}

export function resetMailTemplate(origin: string, accessToken: string, kind: string): Promise<MailTemplate> {
  return apiRequest<MailTemplate>(origin, `/v1/mail-templates/${kind}`, { method: "DELETE", accessToken });
}

// ---- Shared helpers ----

/** Questions that apply to a program: those for every program, plus its own. */
export function fieldsForProgram(fields: FormField[], programId: string): FormField[] {
  return fields.filter((f) => f.program_id === null || f.program_id === programId);
}

/** What's missing before an application can be sent, the same rules the backend checks. */
export function missingAnswers(fields: FormField[], answers: Record<string, string>): string[] {
  return fields
    .filter((f) => f.required)
    .filter((f) => {
      const value = (answers[f.id] ?? "").trim();
      return f.field_type === "checkbox" ? value !== "true" : value === "";
    })
    .map((f) => f.label);
}

export const STATUS_LABELS: Record<ApplicationStatus, string> = {
  submitted: "Submitted",
  under_review: "Under review",
  accepted: "Accepted",
  rejected: "Not offered a place",
  withdrawn: "Withdrawn",
};
