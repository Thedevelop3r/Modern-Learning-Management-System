import { afterEach, describe, expect, it, vi } from "vitest";
import { gradeSubmission, listSubmissions } from "./submissions";

describe("submissions api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists an assignment's submissions", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listSubmissions("http://api.test", "token-123", "assign-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/assignments/assign-1/submissions");
  });

  it("PATCHes a grade onto a submission", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await gradeSubmission("http://api.test", "token-123", "sub-1", { score: 95 });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/submissions/sub-1/grade");
    expect(init.method).toBe("PATCH");
    expect(JSON.parse(init.body)).toEqual({ score: 95 });
  });
});
