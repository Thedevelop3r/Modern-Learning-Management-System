import { requestJson } from "@/lib/api/http";
import type { TokenResponse } from "@/lib/api/types";

export interface TwoFactorStatus {
  enabled: boolean;
  required: boolean;
  recovery_codes_left: number;
}

export interface TwoFactorSetup {
  secret: string;
  otpauth_uri: string;
}

export interface RecoveryCodesResponse {
  recovery_codes: string[];
}

export function completeTwoFactorLogin(
  apiOrigin: string,
  challenge: string,
  code: string,
  extraHeaders?: Record<string, string>,
): Promise<TokenResponse> {
  return requestJson<TokenResponse>(`${apiOrigin}/v1/auth/login/two-factor`, {
    method: "POST",
    headers: extraHeaders,
    body: JSON.stringify({ challenge, code }),
  });
}

export function getTwoFactorStatus(
  apiOrigin: string,
  accessToken: string,
): Promise<TwoFactorStatus> {
  return requestJson<TwoFactorStatus>(`${apiOrigin}/v1/me/two-factor`, {
    method: "GET",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function setupTwoFactor(apiOrigin: string, accessToken: string): Promise<TwoFactorSetup> {
  return requestJson<TwoFactorSetup>(`${apiOrigin}/v1/me/two-factor/setup`, {
    method: "POST",
    headers: { Authorization: `Bearer ${accessToken}` },
  });
}

export function confirmTwoFactor(
  apiOrigin: string,
  accessToken: string,
  code: string,
): Promise<RecoveryCodesResponse> {
  return requestJson<RecoveryCodesResponse>(`${apiOrigin}/v1/me/two-factor/confirm`, {
    method: "POST",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify({ code }),
  });
}

export function regenerateRecoveryCodes(
  apiOrigin: string,
  accessToken: string,
  password: string,
): Promise<RecoveryCodesResponse> {
  return requestJson<RecoveryCodesResponse>(`${apiOrigin}/v1/me/two-factor/recovery-codes`, {
    method: "POST",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify({ password }),
  });
}

export function disableTwoFactor(
  apiOrigin: string,
  accessToken: string,
  password: string,
): Promise<void> {
  return requestJson<void>(`${apiOrigin}/v1/me/two-factor`, {
    method: "DELETE",
    headers: { Authorization: `Bearer ${accessToken}` },
    body: JSON.stringify({ password }),
  });
}
