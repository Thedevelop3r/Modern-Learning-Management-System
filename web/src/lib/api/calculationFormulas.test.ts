import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createCalculationFormula,
  deleteCalculationFormula,
  listCalculationFormulas,
} from "./calculationFormulas";

describe("calculationFormulas api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists formulas against /v1/calculation-formulas", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listCalculationFormulas("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/calculation-formulas");
    expect(init.method).toBe("GET");
  });

  it("creates a formula with a POST to /v1/calculation-formulas", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createCalculationFormula("http://api.test", "token-123", {
      name: "Standard GPA",
      formula: "band_grade_points",
      repeated_course_policy: "best",
      rounding_mode: "nearest",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/calculation-formulas");
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body)).toMatchObject({ repeated_course_policy: "best" });
  });

  it("deletes a formula with a DELETE to /v1/calculation-formulas/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteCalculationFormula("http://api.test", "token-123", "formula-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/calculation-formulas/formula-1");
    expect(init.method).toBe("DELETE");
  });
});
