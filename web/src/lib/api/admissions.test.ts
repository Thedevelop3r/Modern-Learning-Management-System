import { afterEach, describe, expect, it, vi } from "vitest";
import {
  acceptApplication,
  admissionsFunnel,
  admissionsFunnelByProgram,
  getApplication,
  listApplications,
  meritList,
  recordEntranceTestScore,
  scheduleEntranceTest,
  updateApplicationStatus,
} from "./admissions";

describe("admissions api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists applications, optionally filtered", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listApplications("http://tenant.test", "token-123", { status: "submitted" });

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications?status=submitted");
  });

  it("reads one application's detail", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getApplication("http://tenant.test", "token-123", "app-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/app-1");
  });

  it("updates application status with a PATCH", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await updateApplicationStatus("http://tenant.test", "token-123", "app-1", {
      status: "rejected",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/app-1/status");
    expect(init.method).toBe("PATCH");
  });

  it("schedules an entrance test with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await scheduleEntranceTest("http://tenant.test", "token-123", "app-1", {
      test_date: "2026-11-02",
      starts_at: "09:00",
      ends_at: "11:00",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/app-1/entrance-test");
    expect(init.method).toBe("PUT");
  });

  it("records an entrance test score with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await recordEntranceTestScore("http://tenant.test", "token-123", "app-1", { score: 82.5 });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/app-1/entrance-test/score");
    expect(init.method).toBe("PUT");
  });

  it("reads a program's merit list", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await meritList("http://tenant.test", "token-123", "prog-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/merit-list?program_id=prog-1");
  });

  it("reads the organization-wide admissions funnel", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await admissionsFunnel("http://tenant.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/funnel");
  });

  it("reads the per-program admissions funnel", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await admissionsFunnelByProgram("http://tenant.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/funnel/by-program");
  });

  it("accepts an application with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    await acceptApplication("http://tenant.test", "token-123", "app-1", { send_credentials: true });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://tenant.test/v1/applications/app-1/accept");
    expect(init.method).toBe("POST");
  });
});
