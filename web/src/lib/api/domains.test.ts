import { afterEach, describe, expect, it, vi } from "vitest";
import { addDomain, deleteDomain, listDomains, updateDomain, verifyDomain } from "./domains";

describe("domains api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists the organization's custom domains", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listDomains("http://tenant.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/domains");
  });

  it("adds a domain with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    await addDomain("http://tenant.test", "token-123", { hostname: "lms.hps.edu.pk" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/domains");
    expect(init.method).toBe("POST");
  });

  it("verifies a domain with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await verifyDomain("http://tenant.test", "token-123", "lms.hps.edu.pk");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/domains/lms.hps.edu.pk/verify");
    expect(init.method).toBe("POST");
  });

  it("updates a domain's primary flag with a PATCH", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await updateDomain("http://tenant.test", "token-123", "lms.hps.edu.pk", { is_primary: true });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/domains/lms.hps.edu.pk");
    expect(init.method).toBe("PATCH");
  });

  it("deletes a domain", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteDomain("http://tenant.test", "token-123", "lms.hps.edu.pk");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/domains/lms.hps.edu.pk");
    expect(init.method).toBe("DELETE");
  });
});
