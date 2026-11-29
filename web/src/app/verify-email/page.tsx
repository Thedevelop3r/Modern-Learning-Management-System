"use client";

import { Suspense, useEffect, useRef, useState } from "react";
import { useSearchParams } from "next/navigation";
import Link from "next/link";
import Alert from "@mui/material/Alert";
import Button from "@mui/material/Button";
import LinearProgress from "@mui/material/LinearProgress";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import CheckCircleOutlineIcon from "@mui/icons-material/CheckCircleOutline";
import GlassCard from "@/components/ui/GlassCard";
import PublicShell from "@/components/public/PublicShell";
import { ApiError } from "@/lib/api/http";
import { confirmSignup, fetchSignupStatus, workspaceSignInPath } from "@/lib/signupClient";

const POLL_MS = 2000;
const GIVE_UP_MS = 120_000;

type State =
  | { kind: "verifying" }
  | { kind: "provisioning"; slug: string }
  | { kind: "active"; slug: string }
  | { kind: "failed"; slug?: string; message: string };

export default function VerifyEmailPage() {
  return (
    <Suspense fallback={null}>
      <VerifyEmailContent />
    </Suspense>
  );
}

function VerifyEmailContent() {
  const searchParams = useSearchParams();
  const token = searchParams.get("token");
  const [verification, setState] = useState<State>({ kind: "verifying" });
  const state: State = token
    ? verification
    : { kind: "failed", message: "This link is missing its token. Open the link from the email again." };
  // A link works once: never send it twice, even when React runs effects twice in development.
  const started = useRef(false);

  useEffect(() => {
    if (!token || started.current) return;
    started.current = true;
    confirmSignup(token)
      .then((result) => setState({ kind: "provisioning", slug: result.slug }))
      .catch((err) =>
        setState({
          kind: "failed",
          message: err instanceof ApiError ? err.message : "Couldn't confirm the link. Try again in a moment.",
        }),
      );
  }, [token]);

  // The provisioner sets the workspace up within a few seconds of verification.
  const slug = state.kind === "provisioning" ? state.slug : null;
  useEffect(() => {
    if (!slug) return;
    const startedAt = Date.now();
    let timer: number | undefined;
    let cancelled = false;
    const poll = async () => {
      try {
        const { status } = await fetchSignupStatus(slug);
        if (cancelled) return;
        if (status === "active") return setState({ kind: "active", slug });
        if (status === "failed" || status === "suspended") {
          return setState({
            kind: "failed",
            slug,
            message: "Setting up the workspace failed. Contact support and quote the address above.",
          });
        }
      } catch {
        // Keep polling through a brief outage.
      }
      if (Date.now() - startedAt > GIVE_UP_MS) {
        return setState({
          kind: "failed",
          slug,
          message: "This is taking longer than usual. Your email is confirmed; check back in a few minutes.",
        });
      }
      timer = window.setTimeout(poll, POLL_MS);
    };
    void poll();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [slug]);

  return (
    <PublicShell>
      <GlassCard sx={{ p: { xs: 3, md: 4 } }}>
        {state.kind === "verifying" ? (
          <Stack spacing={2}>
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Confirming your email…
            </Typography>
            <LinearProgress />
          </Stack>
        ) : null}

        {state.kind === "provisioning" ? (
          <Stack spacing={2}>
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Email confirmed
            </Typography>
            <Typography color="text.secondary">
              Setting up <strong>{state.slug}</strong>: its database, storage and your
              administrator account. This usually takes a few seconds.
            </Typography>
            <LinearProgress />
          </Stack>
        ) : null}

        {state.kind === "active" ? (
          <Stack spacing={2.5} alignItems="flex-start">
            <CheckCircleOutlineIcon color="success" sx={{ fontSize: 40 }} />
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Your workspace is ready
            </Typography>
            <Typography color="text.secondary">
              <strong>{state.slug}</strong> is set up. Sign in with the email and password you
              chose at signup.
            </Typography>
            <Button component={Link} href={workspaceSignInPath(state.slug)} variant="contained">
              Go to sign in
            </Button>
          </Stack>
        ) : null}

        {state.kind === "failed" ? (
          <Stack spacing={2.5} alignItems="flex-start">
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              {state.slug ? "Almost there" : "This link didn't work"}
            </Typography>
            <Alert severity={state.slug ? "warning" : "error"} sx={{ width: "100%" }}>
              {state.message}
            </Alert>
            {state.slug ? null : (
              <Typography variant="body2" color="text.secondary">
                Links work once and expire after 24 hours. You can{" "}
                <Link href="/signup/resend">get a new link</Link> or{" "}
                <Link href="/signup">start again</Link>.
              </Typography>
            )}
          </Stack>
        ) : null}
      </GlassCard>
    </PublicShell>
  );
}
