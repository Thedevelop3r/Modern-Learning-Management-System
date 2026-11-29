"use client";

import { useState } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import PortalShell from "@/components/portal/PortalShell";
import { ApiError } from "@/lib/api/http";
import { signInApplicant } from "@/lib/applicantClient";

export default function ApplicantSignInPage() {
  const router = useRouter();
  const queryClient = useQueryClient();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [unverified, setUnverified] = useState(false);

  async function submit() {
    setError(null);
    setUnverified(false);
    setBusy(true);
    try {
      await signInApplicant(email.trim(), password);
      await queryClient.invalidateQueries({ queryKey: ["applicant-me"] });
      router.push("/apply/dashboard");
    } catch (err) {
      if (err instanceof ApiError && err.status === 403) setUnverified(true);
      setError(err instanceof ApiError ? err.message : "Couldn't sign in. Try again in a moment.");
      setBusy(false);
    }
  }

  return (
    <PortalShell maxWidth="xs">
      {(portal) => (
        <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
          <Box
            component="form"
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
          >
            <Stack spacing={2.5}>
              <Stack spacing={0.5}>
                <Typography variant="h5" sx={{ fontWeight: 700 }}>
                  Applicant sign-in
                </Typography>
                <Typography color="text.secondary" variant="body2">
                  Applying to {portal.organization_name}. Students and staff sign in to the LMS{" "}
                  <Link href={`/?tenant=${portal.organization_slug}`}>here</Link>.
                </Typography>
              </Stack>
              <TextField
                label="Email"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                fullWidth
                autoComplete="username"
                autoFocus
              />
              <TextField
                label="Password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                fullWidth
                autoComplete="current-password"
              />
              {error ? (
                <Alert severity="error">
                  {error}{" "}
                  {unverified ? (
                    <Link href={`/apply/verify?email=${encodeURIComponent(email.trim())}`}>Enter your code</Link>
                  ) : null}
                </Alert>
              ) : null}
              <Button type="submit" variant="contained" size="large" disabled={busy || !email.trim() || !password}>
                {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Sign in"}
              </Button>
              <Stack direction="row" justifyContent="space-between">
                <Button size="small" component={Link} href="/apply/forgot">
                  Forgot password?
                </Button>
                <Button size="small" component={Link} href="/apply/signup">
                  Create an account
                </Button>
              </Stack>
            </Stack>
          </Box>
        </GlassCard>
      )}
    </PortalShell>
  );
}
