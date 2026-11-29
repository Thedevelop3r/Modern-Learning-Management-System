import { afterEach, describe, expect, it, vi } from "vitest";
import { createGradeScale, deleteGradeScale, listGradeScales } from "./gradeScales";

describe("gradeScales api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists grade scales against /v1/grade-scales", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listGradeScales("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/grade-scales");
    expect(init.method).toBe("GET");
  });

  it("creates a grade scale with a POST to /v1/grade-scales", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createGradeScale("http://api.test", "token-123", {
      name: "Standard",
      bands: [{ min_percent: 90, max_percent: 100, label: "A" }],
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/grade-scales");
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body)).toMatchObject({ name: "Standard" });
  });

  it("deletes a grade scale with a DELETE to /v1/grade-scales/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteGradeScale("http://api.test", "token-123", "scale-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/grade-scales/scale-1");
    expect(init.method).toBe("DELETE");
  });
});
