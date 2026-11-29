import { afterEach, describe, expect, it, vi } from "vitest";
import { analyticsByCampus, analyticsSummary } from "./analytics";

describe("analytics api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads the organisation-wide analytics summary", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await analyticsSummary("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/analytics/summary");
    expect(init.method).toBe("GET");
  });

  it("reads per-campus analytics", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await analyticsByCampus("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/analytics/by-campus");
  });
});
