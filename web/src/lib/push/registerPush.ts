import { registerDevice, unregisterDevice } from "@/lib/api/devices";

const STORAGE_KEY = "mlms.webPushToken";
const SW_PATH = "/firebase-messaging-sw.js";

export type BrowserPushState = "unsupported" | "unconfigured" | "blocked" | "enabled" | "disabled";

export function isPushConfigured(): boolean {
  return Boolean(process.env.NEXT_PUBLIC_FCM_VAPID_KEY?.trim());
}

export function isBrowserPushSupported(): boolean {
  return (
    typeof window !== "undefined" &&
    "serviceWorker" in navigator &&
    "PushManager" in window &&
    "Notification" in window
  );
}

export function getStoredPushToken(): string | null {
  if (typeof window === "undefined") return null;
  try {
    return window.sessionStorage.getItem(STORAGE_KEY);
  } catch {
    return null;
  }
}

function setStoredPushToken(token: string | null): void {
  if (typeof window === "undefined") return;
  try {
    if (token) {
      window.sessionStorage.setItem(STORAGE_KEY, token);
    } else {
      window.sessionStorage.removeItem(STORAGE_KEY);
    }
  } catch {
    // Ignore storage quota / privacy mode errors.
  }
}

export function getBrowserPushState(): BrowserPushState {
  if (!isPushConfigured()) return "unconfigured";
  if (!isBrowserPushSupported()) return "unsupported";
  if (Notification.permission === "denied") return "blocked";
  if (Notification.permission === "granted" && getStoredPushToken()) return "enabled";
  return "disabled";
}

function urlBase64ToUint8Array(base64String: string): Uint8Array<ArrayBuffer> {
  const padding = "=".repeat((4 - (base64String.length % 4)) % 4);
  const base64 = (base64String + padding).replace(/-/g, "+").replace(/_/g, "/");
  const raw = atob(base64);
  const buffer = new ArrayBuffer(raw.length);
  const output = new Uint8Array(buffer);
  for (let i = 0; i < raw.length; i += 1) {
    output[i] = raw.charCodeAt(i);
  }
  return output;
}

/**
 * Prompts for Notification permission (must be called from a user gesture),
 * registers `/firebase-messaging-sw.js`, subscribes via PushManager, and
 * registers the resulting web token with `POST /v1/me/devices`.
 */
export async function enableBrowserPush(
  origin: string,
  accessToken: string,
): Promise<BrowserPushState> {
  if (!isPushConfigured()) return "unconfigured";
  if (!isBrowserPushSupported()) return "unsupported";

  const permission = await Notification.requestPermission();
  if (permission === "denied") return "blocked";
  if (permission !== "granted") return "disabled";

  const vapidKey = process.env.NEXT_PUBLIC_FCM_VAPID_KEY?.trim();
  if (!vapidKey) return "unconfigured";

  const registration = await navigator.serviceWorker.register(SW_PATH);
  let subscription = await registration.pushManager.getSubscription();
  if (!subscription) {
    subscription = await registration.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(vapidKey),
    });
  }

  const token = JSON.stringify(subscription.toJSON());
  await registerDevice(origin, accessToken, "web", token);
  setStoredPushToken(token);
  return "enabled";
}

/**
 * Unsubscribes the browser push subscription and unregisters the token from
 * the backend.
 */
export async function disableBrowserPush(
  origin: string,
  accessToken: string,
): Promise<BrowserPushState> {
  const token = getStoredPushToken();
  if (token) {
    await unregisterDevice(origin, accessToken, token).catch(() => undefined);
    setStoredPushToken(null);
  }
  if (isBrowserPushSupported()) {
    const registration = await navigator.serviceWorker.getRegistration(SW_PATH);
    const subscription = await registration?.pushManager.getSubscription();
    await subscription?.unsubscribe().catch(() => undefined);
  }
  return getBrowserPushState();
}

/**
 * Best-effort cleanup on sign-out so shared school computers stop receiving
 * the previous user's notifications.
 */
export async function unregisterStoredBrowserPush(
  origin: string,
  accessToken: string | null,
): Promise<void> {
  const token = getStoredPushToken();
  setStoredPushToken(null);
  if (!token || !accessToken) return;
  await unregisterDevice(origin, accessToken, token).catch(() => undefined);
}
