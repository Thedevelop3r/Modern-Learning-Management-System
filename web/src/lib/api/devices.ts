import { apiRequest } from "./http";

export type DevicePlatform = "ios" | "android" | "web";

export type DeviceRegistration = {
  platform: DevicePlatform;
  token: string;
};

export function registerDevice(
  origin: string,
  accessToken: string,
  platform: DevicePlatform,
  token: string,
): Promise<DeviceRegistration> {
  return apiRequest<DeviceRegistration>(origin, "/v1/me/devices", {
    method: "POST",
    accessToken,
    body: { platform, token },
  });
}

export function unregisterDevice(
  origin: string,
  accessToken: string,
  token: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/me/devices/${encodeURIComponent(token)}`, {
    method: "DELETE",
    accessToken,
  });
}
