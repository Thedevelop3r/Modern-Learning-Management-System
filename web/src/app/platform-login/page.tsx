"use client";

import { Suspense, useState } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import Box from "@mui/material/Box";
import Container from "@mui/material/Container";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import CircularProgress from "@mui/material/CircularProgress";
import Link from "next/link";
import AuroraBackground from "@/components/ui/AuroraBackground";
import GlassCard from "@/components/ui/GlassCard";
import { usePlatformAuth } from "@/lib/auth/PlatformAuthContext";
import { safeNextPath } from "@/lib/auth/safeNext";
import { useToast } from "@/lib/toast/ToastContext";

export default function PlatformLoginPage() {
  return (
    <Suspense fallback={null}>
      <PlatformLoginPageContent />
    </Suspense>
  );
}

function PlatformLoginPageContent() {
  const { login, status } = usePlatformAuth();
  const { showToast } = useToast();
  const router = useRouter();
  const searchParams = useSearchParams();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submitting = status === "authenticating";

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    setError(null);
    const result = await login(email, password);
    if (result.kind === "error") {
      setError(result.message);
      return;
    }
    showToast(`Welcome back, ${result.me.display_name}.`, "success");
    // Drop anything the router cached while signed out before navigating.
    router.refresh();
    router.push(safeNextPath(searchParams.get("next"), "/provisioner"));
  }

  return (
    <Box sx={{ minHeight: "100dvh", position: "relative", overflow: "hidden" }}>
      <AuroraBackground />
      <Container maxWidth="xs" sx={{ py: { xs: 8, md: 14 } }}>
        <Stack spacing={3}>
          <Stack spacing={0.5} alignItems="center">
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Platform staff sign-in
            </Typography>
            <Typography variant="body2" color="text.secondary" sx={{ textAlign: "center" }}>
              Separate from an organisation&apos;s own sign-in — this is for Modern LMS&apos;s own
              staff.
            </Typography>
          </Stack>

          <GlassCard sx={{ p: { xs: 3, md: 4 } }}>
            <Box component="form" onSubmit={handleSubmit}>
              <Stack spacing={2.5}>
                <TextField
                  label="Email"
                  size="small"
                  fullWidth
                  autoComplete="username"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  disabled={submitting}
                />
                <TextField
                  label="Password"
                  type="password"
                  size="small"
                  fullWidth
                  autoComplete="current-password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  disabled={submitting}
                />

                {error ? (
                  <Typography variant="caption" color="error" sx={{ textAlign: "center" }}>
                    {error}
                  </Typography>
                ) : null}

                <Button
                  type="submit"
                  size="large"
                  fullWidth
                  variant="contained"
                  disabled={submitting || !email || !password}
                >
                  {submitting ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Sign in"}
                </Button>
              </Stack>
            </Box>
          </GlassCard>

          <Typography variant="caption" color="text.secondary" sx={{ textAlign: "center" }}>
            Not platform staff? <Link href="/">Go to the regular sign-in</Link>.
          </Typography>
        </Stack>
      </Container>
    </Box>
  );
}
