import { afterEach, describe, expect, it, vi } from "vitest";
import { platformLogin, platformMe } from "./platformAuth";

describe("platformAuth api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("logs a platform staff member in with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await platformLogin("http://platform.test", "admin@platform.test", "hunter2");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/auth/login");
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body)).toEqual({
      email: "admin@platform.test",
      password: "hunter2",
    });
  });

  it("reads the current platform staff member", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await platformMe("http://platform.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://platform.test/v1/platform/me");
    expect(init.method).toBe("GET");
  });
});
