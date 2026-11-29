import { afterEach, describe, expect, it, vi } from "vitest";
import {
  addSupportNote,
  getOrganization,
  getOrganizationUsage,
  impersonateOrganizationUser,
  listOrganizations,
  listSupportNotes,
  reactivateOrganization,
  suspendOrganization,
} from "./platformOrganizations";

describe("platformOrganizations api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists organizations, optionally filtered", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listOrganizations("http://platform.test", "token-123", { status: "active" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations?status=active");
    expect(init.method).toBe("GET");
  });

  it("reads one organization's detail", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getOrganization("http://platform.test", "token-123", "org-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations/org-1");
  });

  it("reads one organization's usage", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getOrganizationUsage("http://platform.test", "token-123", "org-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations/org-1/usage");
  });

  it("suspends an organization with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await suspendOrganization("http://platform.test", "token-123", "org-1", {
      reason: "Non-payment",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations/org-1/suspend");
    expect(init.method).toBe("POST");
  });

  it("reactivates an organization with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await reactivateOrganization("http://platform.test", "token-123", "org-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations/org-1/reactivate");
    expect(init.method).toBe("POST");
  });

  it("issues an impersonation token with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await impersonateOrganizationUser("http://platform.test", "token-123", "org-1", {
      user: "sara@hps.edu.pk",
      reason: "Support ticket #42",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations/org-1/impersonate");
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body as string)).toEqual({
      user: "sara@hps.edu.pk",
      reason: "Support ticket #42",
    });
  });

  it("lists support notes", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listSupportNotes("http://platform.test", "token-123", "org-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations/org-1/support-notes");
  });

  it("adds a support note with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    await addSupportNote("http://platform.test", "token-123", "org-1", { note: "Called back." });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/organizations/org-1/support-notes");
    expect(init.method).toBe("POST");
  });
});
