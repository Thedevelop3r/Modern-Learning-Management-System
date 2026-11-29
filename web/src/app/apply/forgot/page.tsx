"use client";

import { useState } from "react";
import Link from "next/link";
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
import { forgotPassword, resetPassword } from "@/lib/applicantClient";

/** Forgotten password: a code by email, then a new password. */
export default function ApplicantForgotPage() {
  const [email, setEmail] = useState("");
  const [stage, setStage] = useState<"ask" | "reset" | "done">("ask");
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function run(action: () => Promise<unknown>, next: typeof stage) {
    setError(null);
    setBusy(true);
    try {
      await action();
      setStage(next);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Something went wrong. Try again in a moment.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <PortalShell maxWidth="xs">
      {() => (
        <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
          <Stack spacing={2.5}>
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Reset your password
            </Typography>
            {stage === "done" ? (
              <>
                <Alert severity="success">Your password is changed. Sign in with the new one.</Alert>
                <Button component={Link} href="/apply/signin" variant="contained">
                  Sign in
                </Button>
              </>
            ) : stage === "ask" ? (
              <Box
                component="form"
                onSubmit={(e) => {
                  e.preventDefault();
                  void run(() => forgotPassword(email.trim()), "reset");
                }}
              >
                <Stack spacing={2.5}>
                  <Typography color="text.secondary" variant="body2">
                    We&apos;ll email a 6-digit code to your account&apos;s address (or its fake inbox).
                  </Typography>
                  <TextField label="Email" value={email} onChange={(e) => setEmail(e.target.value)} fullWidth autoFocus />
                  {error ? <Alert severity="error">{error}</Alert> : null}
                  <Button type="submit" variant="contained" disabled={busy || !email.trim()}>
                    {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Send code"}
                  </Button>
                </Stack>
              </Box>
            ) : (
              <Box
                component="form"
                onSubmit={(e) => {
                  e.preventDefault();
                  void run(() => resetPassword(email.trim(), code.trim(), password), "done");
                }}
              >
                <Stack spacing={2.5}>
                  <Alert severity="info">If {email.trim()} has an account, a code is on its way.</Alert>
                  <TextField
                    label="Code"
                    value={code}
                    onChange={(e) => setCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
                    fullWidth
                    autoComplete="one-time-code"
                    slotProps={{ htmlInput: { inputMode: "numeric" } }}
                  />
                  <TextField
                    label="New password"
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    fullWidth
                    autoComplete="new-password"
                    helperText="At least 12 characters"
                  />
                  {error ? <Alert severity="error">{error}</Alert> : null}
                  <Button
                    type="submit"
                    variant="contained"
                    disabled={busy || code.length !== 6 || [...password].length < 12}
                  >
                    {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Change password"}
                  </Button>
                </Stack>
              </Box>
            )}
          </Stack>
        </GlassCard>
      )}
    </PortalShell>
  );
}
