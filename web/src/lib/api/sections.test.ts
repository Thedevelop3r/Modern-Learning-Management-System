import { afterEach, describe, expect, it, vi } from "vitest";
import { createSection, deleteSection, listSections } from "./sections";

describe("sections api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists an offering's sections", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listSections("http://api.test", "token-123", "offering-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/offerings/offering-1/sections");
  });

  it("creates a section with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createSection("http://api.test", "token-123", "offering-1", { code: "A" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/offerings/offering-1/sections");
    expect(init.method).toBe("POST");
  });

  it("deletes a section with a DELETE to /v1/sections/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteSection("http://api.test", "token-123", "section-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1");
    expect(init.method).toBe("DELETE");
  });
});
