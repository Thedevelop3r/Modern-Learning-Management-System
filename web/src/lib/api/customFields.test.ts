import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createDefinition,
  deleteDefinition,
  listDefinitions,
  putStaffValues,
  putStudentValues,
  staffValues,
  studentValues,
} from "./customFields";

describe("customFields api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists definitions filtered by applies_to", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listDefinitions("http://api.test", "token-123", "staff");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/custom-fields?applies_to=staff");
  });

  it("creates a definition with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createDefinition("http://api.test", "token-123", {
      applies_to: "student",
      label: "Blood type",
      field_type: "text",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/custom-fields");
    expect(init.method).toBe("POST");
  });

  it("deletes a definition with a DELETE", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteDefinition("http://api.test", "token-123", "def-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/custom-fields/def-1");
    expect(init.method).toBe("DELETE");
  });

  it("reads a staff member's values", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await staffValues("http://api.test", "token-123", "user-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/staff/user-1/custom-fields");
  });

  it("replaces a staff member's values with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await putStaffValues("http://api.test", "token-123", "user-1", {
      values: [{ definition_id: "def-1", value: "A+" }],
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/staff/user-1/custom-fields");
    expect(init.method).toBe("PUT");
  });

  it("reads a student's values", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await studentValues("http://api.test", "token-123", "user-2");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students/user-2/custom-fields");
  });

  it("replaces a student's values with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await putStudentValues("http://api.test", "token-123", "user-2", { values: [] });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students/user-2/custom-fields");
    expect(init.method).toBe("PUT");
  });
});
