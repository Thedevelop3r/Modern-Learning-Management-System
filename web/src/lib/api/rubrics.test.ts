import { afterEach, describe, expect, it, vi } from "vitest";
import { deleteRubric, getRubric, getRubricScores, putRubric, putRubricScores } from "./rubrics";

describe("rubrics api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads an assignment's rubric", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("null", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    const result = await getRubric("http://api.test", "token-123", "assignment-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/assignments/assignment-1/rubric");
    expect(init.method).toBe("GET");
    expect(result).toBeNull();
  });

  it("saves a rubric with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await putRubric("http://api.test", "token-123", "assignment-1", {
      title: "Essay rubric",
      criteria: [{ title: "Clarity", max_points: 10 }],
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/assignments/assignment-1/rubric");
    expect(init.method).toBe("PUT");
  });

  it("deletes a rubric with a DELETE", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteRubric("http://api.test", "token-123", "assignment-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/assignments/assignment-1/rubric");
    expect(init.method).toBe("DELETE");
  });

  it("reads a submission's rubric scores", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getRubricScores("http://api.test", "token-123", "submission-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/submissions/submission-1/rubric-scores");
  });

  it("saves rubric scores with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await putRubricScores("http://api.test", "token-123", "submission-1", {
      scores: [{ criterion_id: "criterion-1", points: 8 }],
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/submissions/submission-1/rubric-scores");
    expect(init.method).toBe("PUT");
  });
});
