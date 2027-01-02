"use client";

import { createContext, useCallback, useContext, useMemo, useRef, useState } from "react";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { unregisterStoredBrowserPush } from "@/lib/push/registerPush";
import type { Me, TwoFactorChallenge } from "@/lib/api/types";

type AuthStatus = "anonymous" | "authenticating" | "authenticated";

type LoginResult =
  | { kind: "signed-in"; me: Me; accessToken: string }
  | { kind: "two-factor"; challenge: TwoFactorChallenge }
  | { kind: "error"; message: string };

type AuthContextValue = {
  status: AuthStatus;
  accessToken: string | null;
  me: Me | null;
  login: (login: string, password: string) => Promise<LoginResult>;
  completeTwoFactor: (challenge: string, code: string) => Promise<LoginResult>;
  logout: () => Promise<void>;
  /**
   * Signs back in from the httpOnly refresh cookie after a full page load
   * (the access token lives only in memory). Resolves to whether it
   * worked. Concurrent calls share one request: the backend revokes a
   * session whose refresh token is presented twice.
   */
  restore: () => Promise<boolean>;
};

const AuthContext = createContext<AuthContextValue | undefined>(undefined);

export function AuthProvider({ children }: { children: React.ReactNode }) {
  const [status, setStatus] = useState<AuthStatus>("anonymous");
  const [accessToken, setAccessToken] = useState<string | null>(null);
  const [me, setMe] = useState<Me | null>(null);

  const login = useCallback(async (loginValue: string, password: string): Promise<LoginResult> => {
    setStatus("authenticating");
    try {
      const response = await fetch("/api/auth/login", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ login: loginValue, password }),
      });
      const data = await response.json();

      if (!response.ok) {
        setStatus("anonymous");
        return { kind: "error", message: data.detail ?? "Sign in failed." };
      }
      if (data.twoFactor) {
        setStatus("anonymous");
        return { kind: "two-factor", challenge: data.twoFactor };
      }

      setAccessToken(data.accessToken);
      setMe(data.me);
      setStatus("authenticated");
      return { kind: "signed-in", me: data.me, accessToken: data.accessToken };
    } catch {
      setStatus("anonymous");
      return { kind: "error", message: "The backend is unreachable." };
    }
  }, []);

  const logout = useCallback(async () => {
    await unregisterStoredBrowserPush(clientApiOrigin(), accessToken);
    await fetch("/api/auth/logout", { method: "POST" }).catch(() => undefined);
    setAccessToken(null);
    setMe(null);
    setStatus("anonymous");
  }, [accessToken]);

  const restoring = useRef<Promise<boolean> | null>(null);
  const restore = useCallback((): Promise<boolean> => {
    if (restoring.current) return restoring.current;
    setStatus("authenticating");
    restoring.current = (async () => {
      try {
        const response = await fetch("/api/auth/refresh", { method: "POST" });
        if (!response.ok) {
          setStatus("anonymous");
          return false;
        }
        const data = await response.json();
        setAccessToken(data.accessToken);
        setMe(data.me);
        setStatus("authenticated");
        return true;
      } catch {
        setStatus("anonymous");
        return false;
      } finally {
        restoring.current = null;
      }
    })();
    return restoring.current;
  }, []);

  const completeTwoFactor = useCallback(
    async (challenge: string, code: string): Promise<LoginResult> => {
      setStatus("authenticating");
      try {
        const response = await fetch("/api/auth/two-factor", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ challenge, code }),
        });
        const data = await response.json();
        if (!response.ok) {
          setStatus("anonymous");
          return { kind: "error", message: data.detail ?? "Verification failed." };
        }
        setAccessToken(data.accessToken);
        setMe(data.me);
        setStatus("authenticated");
        return { kind: "signed-in", me: data.me, accessToken: data.accessToken };
      } catch {
        setStatus("anonymous");
        return { kind: "error", message: "The backend is unreachable." };
      }
    },
    [],
  );

  const value = useMemo(
    () => ({ status, accessToken, me, login, completeTwoFactor, logout, restore }),
    [status, accessToken, me, login, completeTwoFactor, logout, restore],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthContextValue {
  const context = useContext(AuthContext);
  if (!context) throw new Error("useAuth must be used within an AuthProvider");
  return context;
}
