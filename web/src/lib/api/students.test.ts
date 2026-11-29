import { afterEach, describe, expect, it, vi } from "vitest";
import { admitStudent, listStudents } from "./students";

describe("students api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists students against /v1/students", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listStudents("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students");
    expect(init.method).toBe("GET");
  });

  it("admits a student with a POST to /v1/students", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await admitStudent("http://api.test", "token-123", { first_name: "Zoya", last_name: "Khan" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students");
    expect(init.method).toBe("POST");
    expect(JSON.parse(init.body)).toMatchObject({ first_name: "Zoya" });
  });
});
