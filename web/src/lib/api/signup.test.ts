import { afterEach, describe, expect, it, vi } from "vitest";
import {
  isPlausibleEmail,
  organizationStatus,
  resendSignupLink,
  signUpOrganization,
  signupProblems,
  slugAvailability,
  suggestSlug,
  verifySignup,
  type SignupRequest,
} from "./signup";

const VALID: SignupRequest = {
  organization: {
    name: "High Physics School",
    slug: "hps",
    kind: "school",
    country_code: "PK",
    timezone: "Asia/Karachi",
    default_locale: "en",
    size_band: "101-500",
    contact_phone: "+92-42-1234567",
  },
  admin: { display_name: "Sara Khan", email: "sara@hps.edu.pk", password: "correct horse battery staple" },
  accept_terms: true,
  accept_dpa: true,
};

describe("signup api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("signs an organisation up with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response('{"slug":"hps"}', { status: 202 }));
    vi.stubGlobal("fetch", fetchMock);

    const result = await signUpOrganization("http://platform.test", VALID);

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/signup");
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body)).toEqual(VALID);
    expect(result.slug).toBe("hps");
  });

  it("verifies, resends and reads status", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(new Response('{"slug":"hps","status":"provisioning"}', { status: 200 }))
      .mockResolvedValueOnce(new Response("", { status: 202 }))
      .mockResolvedValueOnce(new Response('{"slug":"hps","status":"active"}', { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await verifySignup("http://platform.test", "tok_1");
    await resendSignupLink("http://platform.test", "hps", "sara@hps.edu.pk");
    const status = await organizationStatus("http://platform.test", "h p");

    expect(String(fetchMock.mock.calls[0][0])).toBe("http://platform.test/v1/signup/verify");
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual({ token: "tok_1" });
    expect(String(fetchMock.mock.calls[1][0])).toBe("http://platform.test/v1/signup/resend");
    expect(JSON.parse(fetchMock.mock.calls[1][1].body)).toEqual({ slug: "hps", email: "sara@hps.edu.pk" });
    expect(String(fetchMock.mock.calls[2][0])).toBe("http://platform.test/v1/organizations/h%20p/status");
    expect(status.status).toBe("active");
  });

  it("checks slug availability with a query parameter", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(new Response('{"slug":"hps","available":true,"reason":null}', { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    const result = await slugAvailability("http://platform.test", "hps");

    expect(String(fetchMock.mock.calls[0][0])).toBe(
      "http://platform.test/v1/signup/slug-availability?slug=hps",
    );
    expect(result.available).toBe(true);
  });
});

describe("suggestSlug", () => {
  it("turns a name into an address", () => {
    expect(suggestSlug("High Physics School")).toBe("high-physics-school");
    expect(suggestSlug("  Lahore Grammar — Gulberg!  ")).toBe("lahore-grammar-gulberg");
    expect(suggestSlug("École Saint-Marc")).toBe("ecole-saint-marc");
    expect(suggestSlug("")).toBe("");
  });

  it("stays within 63 characters without a trailing hyphen", () => {
    const slug = suggestSlug(`${"a".repeat(62)} b`);
    expect(slug.length).toBeLessThanOrEqual(63);
    expect(slug.endsWith("-")).toBe(false);
  });
});

describe("signupProblems", () => {
  it("accepts a complete signup", () => {
    expect(signupProblems(VALID)).toEqual([]);
  });

  it("doesn't need an email address when a fake inbox is asked for", () => {
    expect(
      signupProblems({ ...VALID, admin: { ...VALID.admin, email: "", use_fake_email: true } }),
    ).toEqual([]);
    expect(signupProblems({ ...VALID, admin: { ...VALID.admin, email: "" } })).toHaveLength(1);
  });

  it("reports what the backend would reject", () => {
    const problems = signupProblems({
      organization: { ...VALID.organization, name: "x", country_code: "", contact_phone: "abc" },
      admin: { display_name: " ", email: "not-an-email", password: "short" },
      accept_terms: false,
      accept_dpa: false,
    });
    expect(problems).toHaveLength(8);
  });
});

describe("isPlausibleEmail", () => {
  it("matches the backend's syntax check", () => {
    expect(isPlausibleEmail("sara@hps.edu.pk")).toBe(true);
    expect(isPlausibleEmail(" sara@hps.edu.pk ")).toBe(true);
    for (const bad of ["", "sara", "@hps.pk", "sara@hps", "sara@.pk", "sara@pk.", "a@b@c.pk", "sa ra@hps.pk"]) {
      expect(isPlausibleEmail(bad)).toBe(false);
    }
  });
});
