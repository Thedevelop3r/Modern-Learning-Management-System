import { requestJson } from "@/lib/api/http";

export interface SetupStatus {
  mode: "standalone" | "multi_tenant";
  initialized: boolean;
  requires_setup_token: boolean;
}

export interface SetupRequest {
  org_name: string;
  org_slug?: string;
  org_kind: "school" | "college" | "university";
  country_code: string;
  timezone: string;
  default_locale: string;
  owner_email: string;
  owner_name: string;
  owner_password: string;
  setup_token?: string;
}

export interface SetupResponse {
  tenant_id: string;
  slug: string;
  org_name: string;
  owner_email: string;
}

export function getSetupStatus(apiOrigin: string): Promise<SetupStatus> {
  return requestJson<SetupStatus>(`${apiOrigin}/v1/public/setup-status`, {
    method: "GET",
  });
}

export function completeStandaloneSetup(
  apiOrigin: string,
  payload: SetupRequest,
): Promise<SetupResponse> {
  return requestJson<SetupResponse>(`${apiOrigin}/v1/public/setup`, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}
