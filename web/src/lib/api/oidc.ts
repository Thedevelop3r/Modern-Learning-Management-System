import { requestJson } from "@/lib/api/http";

export interface OidcSettings {
  enabled: boolean;
  display_name: string;
  issuer_url: string;
  client_id: string;
  redirect_uri: string;
  has_client_secret: boolean;
}

export interface UpdateOidcSettingsBody {
  enabled: boolean;
  display_name: string;
  issuer_url: string;
  client_id: string;
  client_secret?: string;
  redirect_uri: string;
}

export interface PublicOidcConfig {
  enabled: boolean;
  display_name: string;
}

export interface OidcStartResponse {
  authorization_url: string;
  state: string;
}

export function getOidcSettings(apiOrigin: string, accessToken: string): Promise<OidcSettings> {
  return requestJson<OidcSettings>(`${apiOrigin}/v1/settings/oidc`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function updateOidcSettings(
  apiOrigin: string,
  accessToken: string,
  body: UpdateOidcSettingsBody,
): Promise<OidcSettings> {
  return requestJson<OidcSettings>(`${apiOrigin}/v1/settings/oidc`, {
    method: "PUT",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify(body),
  });
}

export function getPublicOidcConfig(apiOrigin: string): Promise<PublicOidcConfig> {
  return requestJson<PublicOidcConfig>(`${apiOrigin}/v1/auth/oidc/config`, {
    method: "GET",
  });
}

export function startOidcLogin(apiOrigin: string): Promise<OidcStartResponse> {
  return requestJson<OidcStartResponse>(`${apiOrigin}/v1/auth/oidc/start`, {
    method: "POST",
  });
}
