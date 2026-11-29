import { afterEach, describe, expect, it, vi } from "vitest";
import {
  listNotificationPreferences,
  listNotifications,
  markNotificationRead,
  setNotificationPreference,
} from "./notifications";

describe("notifications api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists the caller's own notifications", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listNotifications("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/notifications");
    expect(init.method).toBe("GET");
  });

  it("marks a notification read with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await markNotificationRead("http://api.test", "token-123", "notification-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/notifications/notification-1/read");
    expect(init.method).toBe("POST");
  });

  it("lists notification preferences", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listNotificationPreferences("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/notification-preferences");
  });

  it("sets a notification preference with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await setNotificationPreference("http://api.test", "token-123", "class_reminder", {
      email: false,
      push: true,
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/notification-preferences/class_reminder");
    expect(init.method).toBe("PUT");
  });
});
