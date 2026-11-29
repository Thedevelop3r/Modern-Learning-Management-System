import { apiRequest } from "./http";
import type { CalendarEvent } from "./types";

export function myCalendar(origin: string, accessToken: string): Promise<CalendarEvent[]> {
  return apiRequest<CalendarEvent[]>(origin, "/v1/me/calendar", { accessToken });
}
