import { apiRequest } from "./http";
import type { AnalyticsSummary, CampusAnalytics } from "./types";

export function analyticsSummary(origin: string, accessToken: string): Promise<AnalyticsSummary> {
  return apiRequest<AnalyticsSummary>(origin, "/v1/analytics/summary", { accessToken });
}

export function analyticsByCampus(origin: string, accessToken: string): Promise<CampusAnalytics[]> {
  return apiRequest<CampusAnalytics[]>(origin, "/v1/analytics/by-campus", { accessToken });
}
