import { afterEach, describe, expect, it, vi } from "vitest";
import { listAtRiskStudents } from "./atRisk";

describe("atRisk api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists a section's at-risk students", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listAtRiskStudents("http://api.test", "token-123", "section-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/at-risk-students");
    expect(init.method).toBe("GET");
  });
});
