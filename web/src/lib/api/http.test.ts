import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiError, apiRequest } from "./http";

describe("apiRequest", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("returns parsed JSON on success", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ hello: "world" }), { status: 200 }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const result = await apiRequest<{ hello: string }>("http://api.test", "/v1/ping");

    expect(result).toEqual({ hello: "world" });
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/ping");
    expect(init.method).toBe("GET");
  });

  it("sends a bearer token and JSON body for authenticated writes", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await apiRequest("http://api.test", "/v1/staff", {
      method: "POST",
      accessToken: "token-123",
      body: { first_name: "Sara" },
    });

    const [, init] = fetchMock.mock.calls[0];
    expect(init.headers.Authorization).toBe("Bearer token-123");
    expect(init.headers["Content-Type"]).toBe("application/json");
    expect(init.body).toBe(JSON.stringify({ first_name: "Sara" }));
  });

  it("throws an ApiError carrying the problem details on failure", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ title: "Forbidden", detail: "Missing user.view" }), {
        status: 403,
      }),
    );
    vi.stubGlobal("fetch", fetchMock);

    await expect(apiRequest("http://api.test", "/v1/staff")).rejects.toMatchObject({
      status: 403,
      message: "Missing user.view",
    });
  });

  it("is an instance of ApiError", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 500 }));
    vi.stubGlobal("fetch", fetchMock);

    try {
      await apiRequest("http://api.test", "/v1/staff");
      expect.unreachable("should have thrown");
    } catch (error) {
      expect(error).toBeInstanceOf(ApiError);
    }
  });
});
