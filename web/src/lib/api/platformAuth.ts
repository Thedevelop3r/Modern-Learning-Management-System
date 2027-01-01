import { apiRequest } from "./http";
import type { PlatformMe, PlatformTokenResponse } from "./types";

export function platformLogin(
  origin: string,
  email: string,
  password: string,
): Promise<PlatformTokenResponse> {
  return apiRequest<PlatformTokenResponse>(origin, "/v1/platform/auth/login", {
    method: "POST",
    body: { email, password },
  });
}

export function platformRefreshTokens(
  origin: string,
  refreshToken: string,
): Promise<PlatformTokenResponse> {
  return apiRequest<PlatformTokenResponse>(origin, "/v1/platform/auth/refresh", {
    method: "POST",
    body: { refresh_token: refreshToken },
  });
}

export function platformMe(origin: string, accessToken: string): Promise<PlatformMe> {
  return apiRequest<PlatformMe>(origin, "/v1/platform/me", { accessToken });
}
