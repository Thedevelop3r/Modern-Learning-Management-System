"use client";

import { useEffect, useRef } from "react";
import Box from "@mui/material/Box";
import CircularProgress from "@mui/material/CircularProgress";
import Paper from "@mui/material/Paper";
import BottomNavigation from "@mui/material/BottomNavigation";
import BottomNavigationAction from "@mui/material/BottomNavigationAction";
import { usePathname, useRouter } from "next/navigation";
import Sidebar from "./Sidebar";
import Topbar from "./Topbar";
import AuroraBackground from "@/components/ui/AuroraBackground";
import { personas, type PersonaKey } from "@/lib/personas";
import { useAuth } from "@/lib/auth/AuthContext";
import { usePlatformAuth } from "@/lib/auth/PlatformAuthContext";

export default function AppShell({
  personaKey,
  title,
  children,
}: {
  personaKey: PersonaKey;
  title: string;
  children: React.ReactNode;
}) {
  const persona = personas[personaKey];
  const pathname = usePathname();
  const router = useRouter();
  const tenantAuth = useAuth();
  const platformAuth = usePlatformAuth();
  const isPlatform = personaKey === "provisioner";
  const status = isPlatform ? platformAuth.status : tenantAuth.status;
  const restore = isPlatform ? platformAuth.restore : tenantAuth.restore;

  const restoreFailed = useRef(false);
  useEffect(() => {
    if (status === "authenticated") {
      restoreFailed.current = false;
      return;
    }
    if (status !== "anonymous" || restoreFailed.current) return;
    let cancelled = false;
    restore().then((ok) => {
      if (!ok) {
        restoreFailed.current = true;
        if (!cancelled) {
          const loginPath = isPlatform ? "/platform-login" : "/";
          router.replace(`${loginPath}?next=${encodeURIComponent(pathname)}`);
        }
      }
    });
    return () => {
      cancelled = true;
    };
  }, [status, restore, router, pathname, isPlatform]);

  return (
    <Box sx={{ display: "flex", minHeight: "100dvh" }}>
      <AuroraBackground />
      <Sidebar persona={persona} />
      <Box sx={{ flexGrow: 1, display: "flex", flexDirection: "column", minWidth: 0 }}>
        <Topbar persona={persona} title={title} />
        <Box
          component="main"
          sx={{
            flexGrow: 1,
            p: { xs: 2, md: 3 },
            pb: { xs: 9, md: 3 },
            animation: "fade-up 420ms ease both",
          }}
        >
          {status === "authenticated" ? (
            children
          ) : (
            <Box
              role="status"
              aria-label="Restoring session"
              sx={{
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                minHeight: "50dvh",
              }}
            >
              <CircularProgress />
            </Box>
          )}
        </Box>
      </Box>

      <Paper
        elevation={0}
        sx={{
          display: { xs: "block", md: "none" },
          position: "fixed",
          bottom: 0,
          left: 0,
          right: 0,
          borderTop: "1px solid",
          borderColor: "divider",
          backdropFilter: "blur(16px)",
        }}
      >
        <BottomNavigation
          showLabels
          value={pathname}
          onChange={(_, value) => router.push(value)}
          sx={{ background: "transparent" }}
        >
          {persona.nav.map((item) => (
            <BottomNavigationAction
              key={item.href}
              label={item.label}
              value={item.href}
              icon={<item.icon fontSize="small" />}
            />
          ))}
        </BottomNavigation>
      </Paper>
    </Box>
  );
}
