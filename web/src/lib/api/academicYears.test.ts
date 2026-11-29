import { afterEach, describe, expect, it, vi } from "vitest";
import { listAcademicYears } from "./academicYears";

describe("listAcademicYears", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads /v1/academic-years with a bearer token", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listAcademicYears("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/academic-years");
    expect(init.headers.Authorization).toBe("Bearer token-123");
  });
});
