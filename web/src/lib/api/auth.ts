import { apiRequest } from "./http";
import type { LoginResponse, Me, TokenResponse } from "./types";

export function login(
  origin: string,
  login: string,
  password: string,
  headers?: Record<string, string>,
): Promise<LoginResponse> {
  return apiRequest<LoginResponse>(origin, "/v1/auth/login", {
    method: "POST",
    body: { login, password },
    headers,
  });
}

/** Rotates a refresh token: the presented one stops working. */
export function refreshTokens(
  origin: string,
  refreshToken: string,
  headers?: Record<string, string>,
): Promise<TokenResponse> {
  return apiRequest<TokenResponse>(origin, "/v1/auth/refresh", {
    method: "POST",
    body: { refresh_token: refreshToken },
    headers,
  });
}

export function fetchMe(
  origin: string,
  accessToken: string,
  headers?: Record<string, string>,
): Promise<Me> {
  return apiRequest<Me>(origin, "/v1/me", { accessToken, headers });
}
