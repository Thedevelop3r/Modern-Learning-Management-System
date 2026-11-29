"use client";

import { Suspense, useState } from "react";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useQuery } from "@tanstack/react-query";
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
import { resendCode, verifyApplicant } from "@/lib/applicantClient";
import { getFakeMailStatus } from "@/lib/fakeMailClient";

export default function VerifyApplicantPage() {
  return (
    <PortalShell maxWidth="sm">
      {() => (
        <Suspense fallback={null}>
          <VerifyForm />
        </Suspense>
      )}
    </PortalShell>
  );
}

function VerifyForm() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const [email, setEmail] = useState(searchParams.get("email") ?? "");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const fakeMail = useQuery({ queryKey: ["fake-mail-status"], queryFn: getFakeMailStatus });
  const fakeDomain = fakeMail.data?.enabled ? fakeMail.data.domain : null;
  const fake = Boolean(fakeDomain) && email.trim().toLowerCase().endsWith(`@${fakeDomain}`);

  async function verify() {
    setError(null);
    setBusy(true);
    try {
      await verifyApplicant(email.trim(), code.trim());
      router.push("/apply/dashboard");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't check the code. Try again in a moment.");
      setBusy(false);
    }
  }

  async function resend() {
    setError(null);
    try {
      await resendCode(email.trim());
      setNotice("If that account is waiting for a code, a new one is on its way (at most once a minute).");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't send a new code.");
    }
  }

  return (
    <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
      <Box
        component="form"
        onSubmit={(e) => {
          e.preventDefault();
          void verify();
        }}
      >
        <Stack spacing={2.5}>
          <Stack spacing={0.5}>
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Confirm your email
            </Typography>
            <Typography color="text.secondary">
              Enter the 6-digit code we sent. It expires after 15 minutes.
            </Typography>
          </Stack>
          {fake ? (
            <Alert severity="info">
              Your code is in your fake inbox:{" "}
              <a href={`/fake-email-signin?address=${encodeURIComponent(email.trim())}`} target="_blank" rel="noreferrer">
                open Fake email
              </a>
              .
            </Alert>
          ) : null}
          <TextField
            label="Email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            fullWidth
            autoComplete="email"
          />
          <TextField
            label="Code"
            value={code}
            onChange={(e) => setCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
            fullWidth
            autoFocus
            autoComplete="one-time-code"
            slotProps={{ htmlInput: { inputMode: "numeric", style: { letterSpacing: "0.4em", fontSize: 22 } } }}
          />
          {error ? <Alert severity="error">{error}</Alert> : null}
          {notice ? <Alert severity="success">{notice}</Alert> : null}
          <Button type="submit" variant="contained" size="large" disabled={busy || code.length !== 6 || !email.trim()}>
            {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Confirm"}
          </Button>
          <Stack direction="row" justifyContent="space-between">
            <Button size="small" onClick={() => void resend()} disabled={!email.trim()}>
              Send a new code
            </Button>
            <Button size="small" component={Link} href="/apply/signin">
              Sign in instead
            </Button>
          </Stack>
        </Stack>
      </Box>
    </GlassCard>
  );
}
