"use client";

import Link from "next/link";
import { useQuery } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Container from "@mui/material/Container";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import AuroraBackground from "@/components/ui/AuroraBackground";
import { ApiError } from "@/lib/api/http";
import type { PublicPortal } from "@/lib/api/portal";
import { getPortal } from "@/lib/applicantClient";

/** The organisation's portal, shared by every `/apply` page. */
export function usePortal() {
  return useQuery({ queryKey: ["admission-portal"], queryFn: getPortal, retry: false });
}

type PortalShellProps = {
  children: (portal: PublicPortal) => React.ReactNode;
  maxWidth?: "xs" | "sm" | "md" | "lg";
  action?: React.ReactNode;
};

/**
 * Frame for the admission portal: the organisation's name as the header,
 * and a clear message when no organisation is selected (the portal is
 * reached as `/apply?tenant={slug}`, which pins it for the session).
 */
export default function PortalShell({ children, maxWidth = "md", action }: PortalShellProps) {
  const portal = usePortal();
  return (
    <Box sx={{ minHeight: "100dvh", position: "relative", overflow: "hidden" }}>
      <AuroraBackground />
      <Container maxWidth={maxWidth} sx={{ py: { xs: 4, md: 6 }, px: { xs: 2, sm: 3 } }}>
        <Stack direction="row" alignItems="center" justifyContent="space-between" spacing={2} sx={{ mb: { xs: 3, md: 5 } }}>
          <Link href="/apply" style={{ textDecoration: "none", color: "inherit", minWidth: 0 }}>
            <Stack direction="row" alignItems="center" spacing={1.5} sx={{ minWidth: 0 }}>
              <Box
                sx={{
                  width: 34,
                  height: 34,
                  flexShrink: 0,
                  borderRadius: "9px",
                  display: "grid",
                  placeItems: "center",
                  background: "linear-gradient(135deg, #6366F1, #22D3EE)",
                }}
              >
                <Typography sx={{ fontWeight: 800, fontSize: 15, color: "#fff" }}>
                  {portal.data?.organization_name.charAt(0).toUpperCase() ?? "M"}
                </Typography>
              </Box>
              <Box sx={{ minWidth: 0 }}>
                <Typography variant="subtitle1" sx={{ fontWeight: 700, lineHeight: 1.2 }} noWrap>
                  {portal.data?.organization_name ?? "Admissions"}
                </Typography>
                <Typography variant="caption" color="text.secondary">
                  Admission portal
                </Typography>
              </Box>
            </Stack>
          </Link>
          {action}
        </Stack>
        {portal.isLoading ? null : portal.isError || !portal.data ? (
          <Alert severity="warning">
            {portal.error instanceof ApiError && portal.error.status === 404
              ? "No organisation is selected. Open the admission portal link your school or college shared (it ends in ?tenant=…)."
              : "The admission portal couldn't be loaded. Try again in a moment."}
          </Alert>
        ) : (
          children(portal.data)
        )}
      </Container>
    </Box>
  );
}
