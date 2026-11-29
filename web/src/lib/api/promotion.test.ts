import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createProgramLevel,
  deleteProgramLevel,
  getPromotionRule,
  listProgramLevels,
  promoteLevel,
  setPromotionRule,
} from "./promotion";

describe("promotion api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists a program's levels", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listProgramLevels("http://api.test", "token-123", "program-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/programs/program-1/levels");
  });

  it("creates a level with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createProgramLevel("http://api.test", "token-123", "program-1", { name: "Year 1", sequence: 1 });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/programs/program-1/levels");
    expect(init.method).toBe("POST");
  });

  it("deletes a level by program and level id", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteProgramLevel("http://api.test", "token-123", "program-1", "level-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/programs/program-1/levels/level-1");
    expect(init.method).toBe("DELETE");
  });

  it("reads a level's promotion rule", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getPromotionRule("http://api.test", "token-123", "level-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/program-levels/level-1/promotion-rule");
  });

  it("sets a level's promotion rule with PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await setPromotionRule("http://api.test", "token-123", "level-1", { min_gpa_to_promote: 2.0 });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/program-levels/level-1/promotion-rule");
    expect(init.method).toBe("PUT");
  });

  it("runs promotion with a POST and term_id query param", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await promoteLevel("http://api.test", "token-123", "level-1", "term-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/program-levels/level-1/promote?term_id=term-1");
    expect(init.method).toBe("POST");
  });
});
