import { afterEach, describe, expect, it, vi } from "vitest";
import { myCalendar } from "./calendar";

describe("myCalendar", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads /v1/me/calendar with a bearer token", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myCalendar("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/calendar");
    expect(init.headers.Authorization).toBe("Bearer token-123");
  });
});
