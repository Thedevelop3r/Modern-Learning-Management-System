import { apiRequest } from "./http";
import type { AppNotification, NotificationPreference, SetPreferenceBody } from "./types";

export function listNotifications(origin: string, accessToken: string): Promise<AppNotification[]> {
  return apiRequest<AppNotification[]>(origin, "/v1/me/notifications", { accessToken });
}

export function markNotificationRead(
  origin: string,
  accessToken: string,
  id: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/me/notifications/${id}/read`, {
    method: "POST",
    accessToken,
  });
}

export function listNotificationPreferences(
  origin: string,
  accessToken: string,
): Promise<NotificationPreference[]> {
  return apiRequest<NotificationPreference[]>(origin, "/v1/me/notification-preferences", {
    accessToken,
  });
}

export function setNotificationPreference(
  origin: string,
  accessToken: string,
  kind: string,
  body: SetPreferenceBody,
): Promise<NotificationPreference> {
  return apiRequest<NotificationPreference>(origin, `/v1/me/notification-preferences/${kind}`, {
    method: "PUT",
    accessToken,
    body,
  });
}
