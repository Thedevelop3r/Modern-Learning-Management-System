import { afterEach, describe, expect, it, vi } from "vitest";
import { createOffering, deleteOffering, listOfferings } from "./offerings";

describe("offerings api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists offerings with no filters against /v1/offerings", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listOfferings("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/offerings");
  });

  it("lists offerings filtered by term and course", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listOfferings("http://api.test", "token-123", { termId: "term-1", courseId: "course-1" });

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/offerings?term_id=term-1&course_id=course-1");
  });

  it("creates an offering with a POST to /v1/offerings", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createOffering("http://api.test", "token-123", { course_id: "course-1", term_id: "term-1" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/offerings");
    expect(init.method).toBe("POST");
  });

  it("deletes an offering with a DELETE to /v1/offerings/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteOffering("http://api.test", "token-123", "offering-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/offerings/offering-1");
    expect(init.method).toBe("DELETE");
  });
});
