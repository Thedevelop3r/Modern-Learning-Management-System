import { afterEach, describe, expect, it, vi } from "vitest";
import {
  applicantLogin,
  fetchPublicPortal,
  fieldsForProgram,
  isProxiedApplicantPath,
  missingAnswers,
  savePortalSettings,
  type FormField,
} from "./portal";

const field = (id: string, overrides: Partial<FormField> = {}): FormField => ({
  id,
  label: id,
  help_text: null,
  field_type: "text",
  options: null,
  required: false,
  program_id: null,
  position: 0,
  ...overrides,
});

describe("portal form helpers", () => {
  const fields = [
    field("why", { required: true }),
    field("marks", { required: true, program_id: "bscs", field_type: "number" }),
    field("portfolio", { program_id: "bba" }),
    field("agree", { required: true, field_type: "checkbox" }),
  ];

  it("keeps every-program questions and the chosen program's own", () => {
    expect(fieldsForProgram(fields, "bscs").map((f) => f.id)).toEqual(["why", "marks", "agree"]);
    expect(fieldsForProgram(fields, "bba").map((f) => f.id)).toEqual(["why", "portfolio", "agree"]);
  });

  it("lists required questions still unanswered, with unticked boxes", () => {
    const forBscs = fieldsForProgram(fields, "bscs");
    expect(missingAnswers(forBscs, {})).toEqual(["why", "marks", "agree"]);
    expect(missingAnswers(forBscs, { why: "  ", marks: "900", agree: "" })).toEqual(["why", "agree"]);
    expect(missingAnswers(forBscs, { why: "Physics", marks: "900", agree: "true" })).toEqual([]);
  });
});

describe("applicant proxy paths", () => {
  it("forwards only an applicant's own endpoints", () => {
    const id = "0192f0c4-7d1a-7b3e-9a10-123456789abc";
    for (const ok of ["me", "applications", `applications/${id}`, `applications/${id}/withdraw`, `applications/${id}/documents`]) {
      expect(isProxiedApplicantPath(ok)).toBe(true);
    }
    for (const bad of ["signup", "login", `applications/${id}/accept`, "applications/x", "../applications", "me/x", ""]) {
      expect(isProxiedApplicantPath(bad)).toBe(false);
    }
  });
});

describe("portal api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("names the organisation with forwarded headers from the BFF", async () => {
    const fetchMock = vi.fn().mockImplementation(async () => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await fetchPublicPortal("http://lms-api:8080", { headers: { "X-Forwarded-Host": "lgs.modernlms.localhost" } });
    await applicantLogin("http://lms-api:8080", "a@b.pk", "pw", { headers: { "X-Forwarded-Host": "lgs.modernlms.localhost" } });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://lms-api:8080/v1/public/admission-portal");
    expect(init.headers["X-Forwarded-Host"]).toBe("lgs.modernlms.localhost");
    const [loginUrl, loginInit] = fetchMock.mock.calls[1];
    expect(String(loginUrl)).toBe("http://lms-api:8080/v1/applicant/login");
    expect(JSON.parse(loginInit.body)).toEqual({ email: "a@b.pk", password: "pw" });
  });

  it("saves portal settings with the staff token", async () => {
    const fetchMock = vi.fn().mockImplementation(async () => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await savePortalSettings("http://tenant.test", "tok", {
      is_open: true,
      require_account: true,
      headline: "Admissions 2027",
      intro: null,
      requirements: null,
      contact_email: null,
      contact_phone: null,
      opens_on: null,
      closes_on: null,
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/admission-portal");
    expect(init.method).toBe("PUT");
    expect(init.headers.Authorization).toBe("Bearer tok");
  });
});
