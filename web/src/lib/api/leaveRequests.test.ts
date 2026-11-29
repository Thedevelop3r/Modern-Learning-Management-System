import { afterEach, describe, expect, it, vi } from "vitest";
import {
  approveLeaveRequest,
  createLeaveRequest,
  listLeaveRequests,
  myLeaveRequests,
  rejectLeaveRequest,
} from "./leaveRequests";

describe("leaveRequests api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("reads the caller's own leave requests", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myLeaveRequests("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/leave-requests");
    expect(init.method).toBe("GET");
  });

  it("creates a leave request with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createLeaveRequest("http://api.test", "token-123", {
      starts_on: "2026-01-01",
      ends_on: "2026-01-03",
      reason: "Family emergency",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/leave-requests");
    expect(init.method).toBe("POST");
  });

  it("lists leave requests filtered by state", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listLeaveRequests("http://api.test", "token-123", "pending");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/leave-requests?state=pending");
  });

  it("approves a leave request with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await approveLeaveRequest("http://api.test", "token-123", "request-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/leave-requests/request-1/approve");
    expect(init.method).toBe("POST");
  });

  it("rejects a leave request with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await rejectLeaveRequest("http://api.test", "token-123", "request-1", {
      note: "Overlaps with exams",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/leave-requests/request-1/reject");
    expect(init.method).toBe("POST");
  });
});
