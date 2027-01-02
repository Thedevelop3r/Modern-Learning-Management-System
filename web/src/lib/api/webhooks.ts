import { requestJson } from "@/lib/api/http";

export const WEBHOOK_EVENTS = [
  "student.created",
  "invoice.paid",
  "grade.published",
  "enrollment.created",
  "attendance.marked",
] as const;

export interface WebhookEndpoint {
  id: string;
  url: string;
  events: string[];
  active: boolean;
  created_at: string;
}

export interface CreatedWebhook extends WebhookEndpoint {
  secret: string;
}

export interface WebhookDelivery {
  id: string;
  endpoint_id: string;
  event_type: string;
  status_code: number | null;
  attempt: number;
  succeeded: boolean;
  error: string | null;
  delivered_at: string;
}

export function listWebhooks(apiOrigin: string, accessToken: string): Promise<WebhookEndpoint[]> {
  return requestJson<WebhookEndpoint[]>(`${apiOrigin}/v1/webhooks`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function createWebhook(
  apiOrigin: string,
  accessToken: string,
  body: { url: string; events: string[] },
): Promise<CreatedWebhook> {
  return requestJson<CreatedWebhook>(`${apiOrigin}/v1/webhooks`, {
    method: "POST",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify(body),
  });
}

export function deleteWebhook(
  apiOrigin: string,
  accessToken: string,
  id: string,
): Promise<void> {
  return requestJson<void>(`${apiOrigin}/v1/webhooks/${id}`, {
    method: "DELETE",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function listWebhookDeliveries(
  apiOrigin: string,
  accessToken: string,
  id: string,
): Promise<WebhookDelivery[]> {
  return requestJson<WebhookDelivery[]>(`${apiOrigin}/v1/webhooks/${id}/deliveries`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}
