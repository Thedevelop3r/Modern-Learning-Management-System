import { requestJson } from "@/lib/api/http";

export interface SystemHealth {
  version: string;
  deployment_mode: "standalone" | "multi_tenant";
  database_ok: boolean;
  storage_ok: boolean;
  events_connected: boolean;
  bucket_name: string;
  users_count: number;
  courses_count: number;
}

export function getSystemHealth(apiOrigin: string, accessToken: string): Promise<SystemHealth> {
  return requestJson<SystemHealth>(`${apiOrigin}/v1/system/health`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function sendTestEmail(
  apiOrigin: string,
  accessToken: string,
  to: string,
): Promise<{ sent_to: string }> {
  return requestJson<{ sent_to: string }>(`${apiOrigin}/v1/system/test-email`, {
    method: "POST",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify({ to }),
  });
}
