import { afterEach, describe, expect, it, vi } from "vitest";
import { checkIn, createCheckinSession } from "./checkin";

describe("checkin api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("creates a check-in session and reads the code/expiry headers", async () => {
    const png = new Blob([new Uint8Array([1, 2, 3])], { type: "image/png" });
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(png, {
        status: 200,
        headers: {
          "Content-Type": "image/png",
          "x-checkin-code": "abc123",
          "x-checkin-expires-at": "2026-01-01T00:10:00Z",
        },
      }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const result = await createCheckinSession("http://api.test", "token-123", "section-1", {
      session_date: "2026-01-01",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/checkin-sessions");
    expect(init.method).toBe("POST");
    expect(result.code).toBe("abc123");
    expect(result.expiresAt).toBe("2026-01-01T00:10:00Z");
    expect(result.png.type).toBe("image/png");
  });

  it("checks in with a POST to /v1/checkin", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await checkIn("http://api.test", "token-123", { code: "abc123" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/checkin");
    expect(init.method).toBe("POST");
  });
});
