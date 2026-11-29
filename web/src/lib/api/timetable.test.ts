import { afterEach, describe, expect, it, vi } from "vitest";
import { createPeriod, deletePeriod, listPeriods } from "./timetable";

describe("timetable api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists a section's timetable periods", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listPeriods("http://api.test", "token-123", "section-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/timetable");
  });

  it("creates a period with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createPeriod("http://api.test", "token-123", "section-1", {
      day_of_week: 1,
      starts_at: "08:30",
      ends_at: "09:15",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/timetable");
    expect(init.method).toBe("POST");
  });

  it("deletes a period with a DELETE to /v1/timetable/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deletePeriod("http://api.test", "token-123", "period-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/timetable/period-1");
    expect(init.method).toBe("DELETE");
  });
});
