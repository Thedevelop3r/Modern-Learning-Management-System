import { afterEach, describe, expect, it, vi } from "vitest";
import { myExams } from "./exams";

describe("myExams", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads /v1/me/exams with a bearer token", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myExams("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/exams");
    expect(init.headers.Authorization).toBe("Bearer token-123");
  });
});
