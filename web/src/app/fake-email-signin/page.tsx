"use client";

import { Suspense, useState } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import { useQuery } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Stack from "@mui/material/Stack";
import Tab from "@mui/material/Tab";
import Tabs from "@mui/material/Tabs";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import PublicShell from "@/components/public/PublicShell";
import FakeMailBanner from "@/components/mail/FakeMailBanner";
import FakeCredentials from "@/components/mail/FakeCredentials";
import { ApiError } from "@/lib/api/http";
import type { NewFakeMailbox } from "@/lib/api/fakeMail";
import { createInbox, getFakeMailStatus, signInToInbox } from "@/lib/fakeMailClient";

export default function FakeEmailSignInPage() {
  return (
    <Suspense fallback={null}>
      <FakeEmailSignIn />
    </Suspense>
  );
}

function FakeEmailSignIn() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const [tab, setTab] = useState<"signin" | "create">(searchParams.get("create") ? "create" : "signin");
  const [address, setAddress] = useState(searchParams.get("address") ?? "");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [created, setCreated] = useState<NewFakeMailbox | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const status = useQuery({ queryKey: ["fake-mail-status"], queryFn: getFakeMailStatus });
  const disabled = status.data && !status.data.enabled;

  async function signIn(withAddress: string, withPassword: string) {
    setError(null);
    setBusy(true);
    try {
      await signInToInbox(withAddress.trim(), withPassword);
      router.push(searchParams.get("next") ?? "/fake-email");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't sign in. Try again in a moment.");
      setBusy(false);
    }
  }

  async function create() {
    setError(null);
    setBusy(true);
    try {
      setCreated(await createInbox(name.trim()));
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Couldn't create an inbox. Try again in a moment.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <PublicShell maxWidth="sm">
      <FakeMailBanner />
      <GlassCard sx={{ p: { xs: 2.5, md: 4 } }}>
        <Stack spacing={2.5}>
          <Stack spacing={0.5}>
            <Typography variant="h5" sx={{ fontWeight: 700 }}>
              Fake email
            </Typography>
            <Typography color="text.secondary">
              Read the verification codes, sign-in details and messages sent to a fake address.
            </Typography>
          </Stack>

          {disabled ? (
            <Alert severity="info">Fake email isn&apos;t available on this deployment.</Alert>
          ) : (
            <>
              <Tabs value={tab} onChange={(_, value) => { setTab(value); setError(null); }}>
                <Tab value="signin" label="Sign in" />
                <Tab value="create" label="Create an inbox" />
              </Tabs>

              {tab === "signin" ? (
                <Box
                  component="form"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void signIn(address, password);
                  }}
                >
                  <Stack spacing={2.5}>
                    <TextField
                      label="Fake email address"
                      placeholder="name.k7f2@fakemail.localhost"
                      value={address}
                      onChange={(e) => setAddress(e.target.value)}
                      fullWidth
                      autoComplete="username"
                    />
                    <TextField
                      label="Password"
                      type="password"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      fullWidth
                      autoComplete="current-password"
                    />
                    {error ? <Alert severity="error">{error}</Alert> : null}
                    <Button type="submit" variant="contained" disabled={busy || !address.trim() || !password}>
                      {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Open inbox"}
                    </Button>
                  </Stack>
                </Box>
              ) : created ? (
                <Stack spacing={2.5}>
                  <Alert severity="success">Your fake inbox is ready.</Alert>
                  <FakeCredentials address={created.address} password={created.password} />
                  {error ? <Alert severity="error">{error}</Alert> : null}
                  <Button
                    variant="contained"
                    disabled={busy}
                    onClick={() => void signIn(created.address, created.password)}
                  >
                    {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Open my inbox"}
                  </Button>
                </Stack>
              ) : (
                <Box
                  component="form"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void create();
                  }}
                >
                  <Stack spacing={2.5}>
                    <Typography variant="body2" color="text.secondary">
                      We&apos;ll make up an address from your name and a password for it.
                    </Typography>
                    <TextField
                      label="Your name"
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      fullWidth
                      autoComplete="name"
                      slotProps={{ htmlInput: { maxLength: 200 } }}
                    />
                    {error ? <Alert severity="error">{error}</Alert> : null}
                    <Button type="submit" variant="contained" disabled={busy || !name.trim()}>
                      {busy ? <CircularProgress size={22} sx={{ color: "#fff" }} /> : "Create inbox"}
                    </Button>
                  </Stack>
                </Box>
              )}
            </>
          )}
        </Stack>
      </GlassCard>
    </PublicShell>
  );
}
