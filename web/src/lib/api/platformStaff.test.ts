import { afterEach, describe, expect, it, vi } from "vitest";
import { invitePlatformStaff, listPlatformStaff, setPlatformStaffStatus } from "./platformStaff";

describe("platformStaff API client", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists platform staff accounts", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify([]), { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listPlatformStaff("http://platform.test", "tok-1");
    expect(fetchMock).toHaveBeenCalledWith(
      new URL("/v1/platform/staff", "http://platform.test"),
      expect.objectContaining({ method: "GET" }),
    );
  });

  it("invites a platform staff account and updates status", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            id: "st-1",
            email: "support@modernlms.test",
            display_name: "Support User",
            role: "support",
            temporary_password: "temp-password-123",
          }),
          { status: 201 },
        ),
      )
      .mockResolvedValueOnce(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    const created = await invitePlatformStaff("http://platform.test", "tok-1", {
      email: "support@modernlms.test",
      display_name: "Support User",
      role: "support",
    });
    expect(created.temporary_password).toBe("temp-password-123");

    await setPlatformStaffStatus("http://platform.test", "tok-1", "st-1", "suspended");
    expect(fetchMock).toHaveBeenLastCalledWith(
      new URL("/v1/platform/staff/st-1", "http://platform.test"),
      expect.objectContaining({ method: "PATCH" }),
    );
  });
});
