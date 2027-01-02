import { requestJson } from "@/lib/api/http";

export interface AuditEntry {
  id: string;
  occurred_at: string;
  actor_user_id: string | null;
  actor_name: string | null;
  action: string;
  target_type: string;
  target_id: string;
  details: Record<string, unknown>;
}

export function listAuditLog(
  apiOrigin: string,
  accessToken: string,
  params?: { limit?: number; before?: string },
): Promise<AuditEntry[]> {
  const qs = new URLSearchParams();
  if (params?.limit) qs.set("limit", String(params.limit));
  if (params?.before) qs.set("before", params.before);
  const suffix = qs.toString() ? `?${qs.toString()}` : "";
  return requestJson<AuditEntry[]>(`${apiOrigin}/v1/audit-log${suffix}`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}
