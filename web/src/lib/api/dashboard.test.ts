import { afterEach, describe, expect, it, vi } from "vitest";
import { myDashboard } from "./dashboard";

describe("myDashboard", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads /v1/me/dashboard with a bearer token", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myDashboard("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/dashboard");
    expect(init.headers.Authorization).toBe("Bearer token-123");
  });
});
