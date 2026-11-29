"use client";

import Box from "@mui/material/Box";
import Container from "@mui/material/Container";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Link from "next/link";
import AuroraBackground from "@/components/ui/AuroraBackground";

type PublicShellProps = {
  children: React.ReactNode;
  maxWidth?: "xs" | "sm" | "md" | "lg";
  /** Shown at the right of the header, e.g. a "Sign in" link. */
  action?: React.ReactNode;
};

/** Page frame for the signed-out pages (signup, email verification): logo, background, centred column. */
export default function PublicShell({ children, maxWidth = "sm", action }: PublicShellProps) {
  return (
    <Box sx={{ minHeight: "100dvh", position: "relative", overflow: "hidden" }}>
      <AuroraBackground />
      <Container maxWidth={maxWidth} sx={{ py: { xs: 4, md: 7 }, px: { xs: 2, sm: 3 } }}>
        <Stack
          direction="row"
          alignItems="center"
          justifyContent="space-between"
          sx={{ mb: { xs: 4, md: 6 } }}
        >
          <Link href="/" style={{ textDecoration: "none", color: "inherit" }}>
            <Stack direction="row" alignItems="center" spacing={1.5}>
              <Box
                sx={{
                  width: 32,
                  height: 32,
                  borderRadius: "9px",
                  display: "grid",
                  placeItems: "center",
                  background: "linear-gradient(135deg, #6366F1, #22D3EE)",
                }}
              >
                <Typography sx={{ fontWeight: 800, fontSize: 15, color: "#fff" }}>M</Typography>
              </Box>
              <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                Modern LMS
              </Typography>
            </Stack>
          </Link>
          {action}
        </Stack>
        {children}
      </Container>
    </Box>
  );
}
