"use client";

import { Suspense, useState } from "react";
import { useSearchParams } from "next/navigation";
import Link from "next/link";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import PublicShell from "@/components/public/PublicShell";
import { ApiError } from "@/lib/api/http";
import { isPlausibleEmail } from "@/lib/api/signup";
import { requestNewSignupLink } from "@/lib/signupClient";

export default function ResendSignupLinkPage() {
  return (
    <Suspense fallback={null}>
      <ResendContent />
    </Suspense>
  );
}

function ResendContent() {
  const searchParams = useSearchParams();
  const [slug, setSlug] = useState(searchParams.get("slug") ?? "");
  const [email, setEmail] = useState(searchParams.get("email") ?? "");
  const [submitting, setSubmitting] = useState(false);
  const [sent, setSent] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    setError(null);
    setSubmitting(true);
    try {
      await requestNewSignupLink(slug.trim().toLowerCase(), email.trim());
      setSent(true);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't send a new link. Try again in a moment.");
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <PublicShell maxWidth="xs">
      <GlassCard sx={{ p: { xs: 3, md: 4 } }}>
        <Stack spacing={2.5}>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Get a new confirmation link
          </Typography>
          {sent ? (
            <>
              <Alert severity="success">
                If <strong>{slug}</strong> is waiting for confirmation from {email}, a new link is
                on its way. New links can be sent once a minute, up to five times.
              </Alert>
              <Typography variant="body2" color="text.secondary">
                <Link href="/">Back to sign in</Link>
              </Typography>
            </>
          ) : (
            <Box component="form" onSubmit={handleSubmit}>
              <Stack spacing={2.5}>
                <Typography variant="body2" color="text.secondary">
                  Enter the organisation address and the email you signed up with.
                </Typography>
                <TextField
                  label="Organisation address"
                  value={slug}
                  onChange={(e) => setSlug(e.target.value)}
                  fullWidth
                  required
                />
                <TextField
                  label="Your email"
                  type="email"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  fullWidth
                  required
                />
                {error ? <Alert severity="error">{error}</Alert> : null}
                <Button
                  type="submit"
                  variant="contained"
                  disabled={submitting || !slug.trim() || !isPlausibleEmail(email)}
                >
                  {submitting ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Send new link"}
                </Button>
              </Stack>
            </Box>
          )}
        </Stack>
      </GlassCard>
    </PublicShell>
  );
}
