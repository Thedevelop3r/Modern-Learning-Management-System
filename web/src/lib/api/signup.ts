import { apiRequest } from "./http";
import type { NewFakeMailbox } from "./fakeMail";

/**
 * `platform-api`'s self-serve organisation signup (README "Try the tenancy
 * flow"). Called from this app's own `/api/signup/*` routes (server side),
 * never straight from the browser: `platform-api` doesn't allow
 * cross-origin calls outside local development.
 */

export type OrganizationKind = "school" | "college" | "university";
export type SizeBand = "1-100" | "101-500" | "501-2000" | "2000+";

export const SIZE_BANDS: SizeBand[] = ["1-100", "101-500", "501-2000", "2000+"];
export const LOCALES = [
  { code: "en", label: "English" },
  { code: "ar", label: "العربية (Arabic)" },
  { code: "ur", label: "اردو (Urdu)" },
  { code: "fa", label: "فارسی (Persian)" },
  { code: "ps", label: "پښتو (Pashto)" },
  { code: "bn", label: "বাংলা (Bengali)" },
  { code: "hi", label: "हिन्दी (Hindi)" },
  { code: "fr", label: "Français (French)" },
  { code: "tr", label: "Türkçe (Turkish)" },
] as const;

export type SignupRequest = {
  organization: {
    name: string;
    slug: string;
    kind: OrganizationKind;
    country_code: string;
    timezone: string;
    default_locale: string;
    size_band: SizeBand;
    contact_phone: string;
  };
  admin: {
    display_name: string;
    /** Ignored when `use_fake_email` is set. */
    email: string;
    password: string;
    /** Development only: make up a fake inbox for the administrator instead. */
    use_fake_email?: boolean;
  };
  accept_terms: boolean;
  accept_dpa: boolean;
};

export type SignupResponse = {
  organization_id: string;
  slug: string;
  /** `pending_verification` after signup, `provisioning` once verified. */
  status: string;
  url: string;
  /** The made-up inbox when `admin.use_fake_email` was set; only in the signup response. */
  fake_mailbox?: NewFakeMailbox;
};

export type OrganizationStatus = {
  slug: string;
  /** `pending_verification`, `provisioning`, `active`, `suspended` or `failed`. */
  status: string;
};

export type SlugAvailability = {
  slug: string;
  available: boolean;
  reason: string | null;
};

export function signUpOrganization(origin: string, body: SignupRequest): Promise<SignupResponse> {
  return apiRequest<SignupResponse>(origin, "/v1/signup", { method: "POST", body });
}

export function verifySignup(origin: string, token: string): Promise<SignupResponse> {
  return apiRequest<SignupResponse>(origin, "/v1/signup/verify", {
    method: "POST",
    body: { token },
  });
}

export function resendSignupLink(origin: string, slug: string, email: string): Promise<void> {
  return apiRequest<void>(origin, "/v1/signup/resend", {
    method: "POST",
    body: { slug, email },
  });
}

export function organizationStatus(origin: string, slug: string): Promise<OrganizationStatus> {
  return apiRequest<OrganizationStatus>(
    origin,
    `/v1/organizations/${encodeURIComponent(slug)}/status`,
  );
}

export function slugAvailability(origin: string, slug: string): Promise<SlugAvailability> {
  return apiRequest<SlugAvailability>(origin, "/v1/signup/slug-availability", {
    searchParams: { slug },
  });
}

/**
 * A suggested organisation address from its name: lower-case ASCII
 * letters and digits joined by single hyphens, at most 63 characters (the
 * backend's own slug rules; it still has the final say).
 */
export function suggestSlug(name: string): string {
  return name
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 63)
    .replace(/-+$/g, "");
}

/** The same checks the backend makes, so the form can say what's wrong first. */
export function signupProblems(body: SignupRequest): string[] {
  const problems: string[] = [];
  const name = body.organization.name.trim();
  if (name.length < 2 || name.length > 200) problems.push("Organisation name must be 2–200 characters.");
  if (!/^[A-Za-z]{2}$/.test(body.organization.country_code.trim())) {
    problems.push("Choose a country.");
  }
  if (!body.organization.timezone.trim()) problems.push("Choose a time zone.");
  const phone = body.organization.contact_phone.trim();
  if (phone.length < 5 || phone.length > 32 || !/^[0-9+\-() ]+$/.test(phone)) {
    problems.push("Enter the organisation's contact phone number (digits, spaces, + - ( ) only).");
  }
  if (!body.admin.display_name.trim()) problems.push("Enter your name.");
  if (!body.admin.use_fake_email && !isPlausibleEmail(body.admin.email)) {
    problems.push("Enter a valid email address.");
  }
  const passwordLength = [...body.admin.password].length;
  if (passwordLength < 12 || passwordLength > 128) problems.push("Password must be 12–128 characters.");
  if (!body.accept_terms) problems.push("Accept the Terms of Service to continue.");
  if (!body.accept_dpa) problems.push("Accept the Data Processing Addendum to continue.");
  return problems;
}

export function isPlausibleEmail(value: string): boolean {
  const email = value.trim();
  const at = email.indexOf("@");
  if (at <= 0 || at !== email.lastIndexOf("@") || email.length > 254 || /\s/.test(email)) return false;
  const domain = email.slice(at + 1);
  return domain.includes(".") && !domain.startsWith(".") && !domain.endsWith(".");
}
