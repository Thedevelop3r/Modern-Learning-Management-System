import { afterEach, describe, expect, it, vi } from "vitest";
import { studentReportCard, studentTranscript } from "./reportCards";

describe("reportCards api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("fetches a student's report card for a term as a blob", async () => {
    const pdf = new Blob(["%PDF-1.4"], { type: "application/pdf" });
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(pdf, { status: 200, headers: { "Content-Type": "application/pdf" } }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const blob = await studentReportCard("http://api.test", "token-123", "student-1", "term-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students/student-1/report-card/term-1");
    expect(init.headers.Authorization).toBe("Bearer token-123");
    expect(blob.type).toBe("application/pdf");
  });

  it("fetches a student's transcript as a blob", async () => {
    const pdf = new Blob(["%PDF-1.4"], { type: "application/pdf" });
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(pdf, { status: 200, headers: { "Content-Type": "application/pdf" } }),
    );
    vi.stubGlobal("fetch", fetchMock);

    await studentTranscript("http://api.test", "token-123", "student-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students/student-1/transcript");
  });
});
