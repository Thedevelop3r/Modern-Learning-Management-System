import { afterEach, describe, expect, it, vi } from "vitest";
import { createProgram, deleteProgram, listPrograms } from "./programs";

describe("programs api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists programs against /v1/programs", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listPrograms("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/programs");
    expect(init.method).toBe("GET");
  });

  it("creates a program with a POST to /v1/programs", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createProgram("http://api.test", "token-123", { code: "BSCS", name: "BS Computer Science" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/programs");
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body)).toEqual({ code: "BSCS", name: "BS Computer Science" });
  });

  it("deletes a program with a DELETE to /v1/programs/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteProgram("http://api.test", "token-123", "program-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/programs/program-1");
    expect(init.method).toBe("DELETE");
  });
});
