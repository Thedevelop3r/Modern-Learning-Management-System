import { afterEach, describe, expect, it, vi } from "vitest";
import { publicPrograms, submitApplication } from "./publicAdmissions";

describe("publicAdmissions api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists public programs with no access token", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await publicPrograms("http://tenant.test");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/public/programs");
    expect(init.headers.Authorization).toBeUndefined();
  });

  it("submits an application with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response('{"id":"app-1"}', { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    const result = await submitApplication("http://tenant.test", {
      program_id: "prog-1",
      first_name: "Ayesha",
      last_name: "Malik",
      email: "ayesha@example.com",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/public/applications");
    expect(init.method).toBe("POST");
    expect(result).toEqual({ id: "app-1" });
  });
});
