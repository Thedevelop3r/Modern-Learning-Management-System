import { afterEach, describe, expect, it, vi } from "vitest";
import { createStaff, listStaff } from "./staff";

describe("staff api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists staff with a bearer token against /v1/staff", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listStaff("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/staff");
    expect(init.method).toBe("GET");
    expect(init.headers.Authorization).toBe("Bearer token-123");
  });

  it("creates staff with a POST to /v1/staff", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(
        JSON.stringify({
          staff: { user_id: "1", staff_id: "S1", username: null, email: "a@b.com", display_name: "A B", first_name: "A", last_name: "B", job_title: null, campus_id: null, department_id: null, status: "active", must_change_password: true },
          temporary_password: "temp",
        }),
        { status: 200 },
      ),
    );
    vi.stubGlobal("fetch", fetchMock);

    const result = await createStaff("http://api.test", "token-123", {
      first_name: "A",
      last_name: "B",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/staff");
    expect(init.method).toBe("POST");
    expect(result.staff.display_name).toBe("A B");
  });
});
