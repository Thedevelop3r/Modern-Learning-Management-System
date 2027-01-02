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

export interface RetentionSettings {
  recordings_days: number;
  chat_messages_days: number;
  audit_log_days: number;
}

export function getRetentionSettings(
  apiOrigin: string,
  accessToken: string,
): Promise<RetentionSettings> {
  return requestJson<RetentionSettings>(`${apiOrigin}/v1/system/retention`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function updateRetentionSettings(
  apiOrigin: string,
  accessToken: string,
  body: RetentionSettings,
): Promise<RetentionSettings> {
  return requestJson<RetentionSettings>(`${apiOrigin}/v1/system/retention`, {
    method: "PUT",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify(body),
  });
}

export async function downloadOrganizationExport(
  apiOrigin: string,
  accessToken: string,
): Promise<void> {
  const response = await fetch(`${apiOrigin}/v1/system/export`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
  if (!response.ok) {
    throw new Error("Could not export organisation data.");
  }
  const blob = await response.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = "organization-export.json";
  a.click();
  URL.revokeObjectURL(url);
}
