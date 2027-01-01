"use client";

import { createContext, useCallback, useContext, useMemo, useRef, useState } from "react";
import type { PlatformMe } from "@/lib/api/types";

type PlatformAuthStatus = "anonymous" | "authenticating" | "authenticated";

type PlatformLoginResult = { kind: "signed-in"; me: PlatformMe } | { kind: "error"; message: string };

type PlatformAuthContextValue = {
  status: PlatformAuthStatus;
  accessToken: string | null;
  me: PlatformMe | null;
  login: (email: string, password: string) => Promise<PlatformLoginResult>;
  logout: () => Promise<void>;
  /**
   * Signs platform staff back in from the httpOnly platform refresh cookie
   * after a full page reload. Concurrent calls share one refresh request.
   */
  restore: () => Promise<boolean>;
};

const PlatformAuthContext = createContext<PlatformAuthContextValue | undefined>(undefined);

/**
 * The platform-staff auth domain — a separate
 * login/token/cookie pair from the tenant-user `AuthContext`, mounted
 * alongside it at the root layout so it survives client-side navigation
 * the same way.
 */
export function PlatformAuthProvider({ children }: { children: React.ReactNode }) {
  const [status, setStatus] = useState<PlatformAuthStatus>("anonymous");
  const [accessToken, setAccessToken] = useState<string | null>(null);
  const [me, setMe] = useState<PlatformMe | null>(null);

  const login = useCallback(async (email: string, password: string): Promise<PlatformLoginResult> => {
    setStatus("authenticating");
    try {
      const response = await fetch("/api/platform-auth/login", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email, password }),
      });
      const data = await response.json();

      if (!response.ok) {
        setStatus("anonymous");
        return { kind: "error", message: data.detail ?? "Sign in failed." };
      }

      setAccessToken(data.accessToken);
      setMe(data.me);
      setStatus("authenticated");
      return { kind: "signed-in", me: data.me };
    } catch {
      setStatus("anonymous");
      return { kind: "error", message: "The platform backend is unreachable." };
    }
  }, []);

  const logout = useCallback(async () => {
    await fetch("/api/platform-auth/logout", { method: "POST" }).catch(() => undefined);
    setAccessToken(null);
    setMe(null);
    setStatus("anonymous");
  }, []);

  const restoring = useRef<Promise<boolean> | null>(null);
  const restore = useCallback((): Promise<boolean> => {
    if (restoring.current) return restoring.current;
    setStatus("authenticating");
    restoring.current = (async () => {
      try {
        const response = await fetch("/api/platform-auth/refresh", { method: "POST" });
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

  const value = useMemo(
    () => ({ status, accessToken, me, login, logout, restore }),
    [status, accessToken, me, login, logout, restore],
  );

  return <PlatformAuthContext.Provider value={value}>{children}</PlatformAuthContext.Provider>;
}

export function usePlatformAuth(): PlatformAuthContextValue {
  const context = useContext(PlatformAuthContext);
  if (!context) throw new Error("usePlatformAuth must be used within a PlatformAuthProvider");
  return context;
}
