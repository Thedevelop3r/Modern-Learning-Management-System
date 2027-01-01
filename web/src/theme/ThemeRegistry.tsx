"use client";

import { createContext, useContext, useEffect, useMemo, useState } from "react";
import CssBaseline from "@mui/material/CssBaseline";
import { ThemeProvider } from "@mui/material/styles";
import { AppRouterCacheProvider } from "@mui/material-nextjs/v15-appRouter";
import { buildTheme } from "./theme";
import { rtlStylisPlugin } from "./rtlPlugin";
import { useI18n } from "@/lib/i18n";

type Mode = "dark" | "light";

const ColorModeContext = createContext<{ mode: Mode; toggle: () => void }>({
  mode: "dark",
  toggle: () => {},
});

export function useColorMode() {
  return useContext(ColorModeContext);
}

const STORAGE_KEY = "mlms-color-mode";

export default function ThemeRegistry({ children }: { children: React.ReactNode }) {
  // Dark-first by default — the "techy" identity reads best dark; a viewer's
  // saved preference (if any) wins on the next paint.
  const [mode, setMode] = useState<Mode>("dark");
  const { dir } = useI18n();

  useEffect(() => {
    try {
      const saved = window.localStorage.getItem(STORAGE_KEY);
      // One-time sync from a persisted preference on mount (can't read
      // localStorage during SSR render) — not the cascading-render case
      // this rule otherwise catches.
      // eslint-disable-next-line react-hooks/set-state-in-effect
      if (saved === "dark" || saved === "light") setMode(saved);
    } catch {
      // localStorage can throw in a private window; dark-first stands.
    }
  }, []);

  const ctx = useMemo(
    () => ({
      mode,
      toggle: () =>
        setMode((prev) => {
          const next = prev === "dark" ? "light" : "dark";
          try {
            window.localStorage.setItem(STORAGE_KEY, next);
          } catch {
            // best-effort only
          }
          return next;
        }),
    }),
    [mode],
  );

  const theme = useMemo(() => buildTheme(mode, dir), [mode, dir]);

  return (
    <AppRouterCacheProvider
      key={dir}
      options={{
        key: dir === "rtl" ? "muirtl" : "mui",
        stylisPlugins: dir === "rtl" ? [rtlStylisPlugin] : [],
      }}
    >
      <ColorModeContext.Provider value={ctx}>
        <ThemeProvider theme={theme}>
          <CssBaseline />
          {children}
        </ThemeProvider>
      </ColorModeContext.Provider>
    </AppRouterCacheProvider>
  );
}
