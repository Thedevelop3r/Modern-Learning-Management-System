import { afterEach, describe, expect, it, vi } from "vitest";
import { addMailDomain, deleteMailDomain, getMailDomain, verifyMailDomain } from "./mailDomains";

describe("mailDomains api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads the organization's sending domain", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getMailDomain("http://tenant.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/mail-domain");
  });

  it("adds a sending domain with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    await addMailDomain("http://tenant.test", "token-123", { domain: "hps.edu.pk" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/mail-domain");
    expect(init.method).toBe("POST");
  });

  it("verifies the sending domain with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await verifyMailDomain("http://tenant.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/mail-domain/verify");
    expect(init.method).toBe("POST");
  });

  it("deletes the sending domain", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteMailDomain("http://tenant.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/mail-domain");
    expect(init.method).toBe("DELETE");
  });
});
