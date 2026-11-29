import { apiRequest } from "./http";
import type { DashboardSummary } from "./types";

export function myDashboard(origin: string, accessToken: string): Promise<DashboardSummary> {
  return apiRequest<DashboardSummary>(origin, "/v1/me/dashboard", { accessToken });
}
