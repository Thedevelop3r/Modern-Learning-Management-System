"use client";

import { useState } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import CircularProgress from "@mui/material/CircularProgress";
import FormControlLabel from "@mui/material/FormControlLabel";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import PortalShell from "@/components/portal/PortalShell";
import FakeCredentials from "@/components/mail/FakeCredentials";
import { ApiError } from "@/lib/api/http";
import type { ApplicantSignupResponse, PublicPortal } from "@/lib/api/portal";
import { isPlausibleEmail } from "@/lib/api/signup";
import { signUpApplicant } from "@/lib/applicantClient";

export default function ApplicantSignupPage() {
  return (
    <PortalShell maxWidth="sm" action={<Button component={Link} href="/apply/signin" size="small">Sign in</Button>}>
      {(portal) => <SignupForm portal={portal} />}
    </PortalShell>
  );
}

function SignupForm({ portal }: { portal: PublicPortal }) {
  const router = useRouter();
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [useFake, setUseFake] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<ApplicantSignupResponse | null>(null);

  const passwordOk = [...password].length >= 12 && [...password].length <= 128;
  const ready = name.trim() !== "" && (useFake || (isPlausibleEmail(email) && passwordOk && confirm === password));
  const verifyHref = (address: string) => `/apply/verify?email=${encodeURIComponent(address)}`;

  async function submit() {
    setError(null);
    setBusy(true);
    try {
      const result = await signUpApplicant(
        useFake
          ? { display_name: name.trim(), use_fake_email: true }
          : { display_name: name.trim(), email: email.trim(), password },
      );
      if (result.fake_mailbox) {
        setDone(result);
      } else {
        router.push(verifyHref(result.email));
      }
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't create your account. Try again in a moment.");
    } finally {
      setBusy(false);
    }
  }

  if (done?.fake_mailbox) {
    return (
      <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
        <Stack spacing={2.5}>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Your account and fake inbox are ready
          </Typography>
          <Typography color="text.secondary">
            We made up this email address for you. It&apos;s also your sign-in for this portal, with
            this password. Your 6-digit verification code is waiting in the fake inbox.
          </Typography>
          <FakeCredentials address={done.fake_mailbox.address} password={done.fake_mailbox.password} />
          <Stack direction={{ xs: "column", sm: "row" }} spacing={1.5}>
            <Button
              variant="outlined"
              href={`/fake-email-signin?address=${encodeURIComponent(done.fake_mailbox.address)}`}
              target="_blank"
              rel="noreferrer"
            >
              Open fake inbox (new tab)
            </Button>
            <Button variant="contained" component={Link} href={verifyHref(done.email)}>
              Enter my code
            </Button>
          </Stack>
        </Stack>
      </GlassCard>
    );
  }

  return (
    <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
      <Box
        component="form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) void submit();
        }}
      >
        <Stack spacing={2.5}>
          <Stack spacing={0.5}>
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Create your applicant account
            </Typography>
            <Typography color="text.secondary">
              One account for all your applications to {portal.organization_name}.
            </Typography>
          </Stack>
          <TextField
            label="Your full name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            fullWidth
            required
            autoFocus
            autoComplete="name"
          />
          {portal.fake_email_available ? (
            <Box>
              <FormControlLabel
                control={<Checkbox checked={useFake} onChange={(e) => setUseFake(e.target.checked)} />}
                label="Use a fake email (development)"
              />
              {useFake ? (
                <Typography variant="body2" color="text.secondary" sx={{ ml: 4 }}>
                  We&apos;ll create a fake email address and password for you. Your verification
                  code and every email about your application will arrive in that fake inbox, which
                  you can read at <Link href="/fake-email-signin">Fake email</Link>.
                </Typography>
              ) : null}
            </Box>
          ) : null}
          {useFake ? null : (
            <>
              <TextField
                label="Email"
                type="email"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                fullWidth
                required
                autoComplete="email"
                error={Boolean(email) && !isPlausibleEmail(email)}
                helperText="We'll send a 6-digit code to confirm it"
              />
              <TextField
                label="Password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                fullWidth
                required
                autoComplete="new-password"
                error={Boolean(password) && !passwordOk}
                helperText="At least 12 characters"
              />
              <TextField
                label="Confirm password"
                type="password"
                value={confirm}
                onChange={(e) => setConfirm(e.target.value)}
                fullWidth
                required
                autoComplete="new-password"
                error={Boolean(confirm) && confirm !== password}
              />
            </>
          )}
          {error ? <Alert severity="error">{error}</Alert> : null}
          <Button type="submit" variant="contained" size="large" disabled={busy || !ready}>
            {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Create account"}
          </Button>
          <Typography variant="body2" color="text.secondary" sx={{ textAlign: "center" }}>
            Already have an account? <Link href="/apply/signin">Sign in</Link>
          </Typography>
        </Stack>
      </Box>
    </GlassCard>
  );
}
