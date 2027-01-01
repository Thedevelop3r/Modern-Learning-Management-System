import { apiRequest, apiRequestWithHeaders } from "./http";
import type { AppNotification, NotificationPreference, SetPreferenceBody } from "./types";

export type NotificationPage = {
  items: AppNotification[];
  nextCursor: string | null;
};

export function listNotifications(origin: string, accessToken: string): Promise<AppNotification[]> {
  return apiRequest<AppNotification[]>(origin, "/v1/me/notifications", { accessToken });
}

export async function listNotificationsPage(
  origin: string,
  accessToken: string,
  params: { limit?: number; before?: string } = {},
): Promise<NotificationPage> {
  const { data, headers } = await apiRequestWithHeaders<AppNotification[]>(
    origin,
    "/v1/me/notifications",
    {
      accessToken,
      searchParams: {
        limit: params.limit !== undefined ? String(params.limit) : undefined,
        before: params.before,
      },
    },
  );
  return {
    items: data,
    nextCursor: headers.get("x-next-cursor"),
  };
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
