import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiError } from "./http";
import { myGpa, myTranscript } from "./gpa";

describe("myGpa", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads /v1/me/gpa with a bearer token", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myGpa("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/gpa");
    expect(init.headers.Authorization).toBe("Bearer token-123");
  });
});

describe("myTranscript", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("fetches the PDF as a blob, not through the JSON client", async () => {
    const pdfBytes = new Blob(["%PDF-1.4"], { type: "application/pdf" });
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(pdfBytes, { status: 200, headers: { "Content-Type": "application/pdf" } }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const blob = await myTranscript("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/transcript");
    expect(init.headers.Authorization).toBe("Bearer token-123");
    expect(blob.type).toBe("application/pdf");
  });

  it("throws an ApiError on failure", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 404 }));
    vi.stubGlobal("fetch", fetchMock);

    await expect(myTranscript("http://api.test", "token-123")).rejects.toBeInstanceOf(ApiError);
  });
});
