import { afterEach, describe, expect, it, vi } from "vitest";
import { enableBrowserPush, getBrowserPushState, isPushConfigured } from "./registerPush";

describe("registerPush", () => {
  const originalVapid = process.env.NEXT_PUBLIC_FCM_VAPID_KEY;

  afterEach(() => {
    if (originalVapid === undefined) {
      delete process.env.NEXT_PUBLIC_FCM_VAPID_KEY;
    } else {
      process.env.NEXT_PUBLIC_FCM_VAPID_KEY = originalVapid;
    }
    vi.restoreAllMocks();
  });

  it("stays quietly unconfigured when NEXT_PUBLIC_FCM_VAPID_KEY is unset", async () => {
    delete process.env.NEXT_PUBLIC_FCM_VAPID_KEY;
    expect(isPushConfigured()).toBe(false);
    expect(getBrowserPushState()).toBe("unconfigured");
    await expect(enableBrowserPush("http://localhost:8080", "jwt")).resolves.toBe("unconfigured");
  });

  it("returns unsupported when PushManager is unavailable", async () => {
    process.env.NEXT_PUBLIC_FCM_VAPID_KEY = "test-vapid-key";
    expect(isPushConfigured()).toBe(true);
    // jsdom does not define PushManager by default.
    expect(getBrowserPushState()).toBe("unsupported");
    await expect(enableBrowserPush("http://localhost:8080", "jwt")).resolves.toBe("unsupported");
  });
});
