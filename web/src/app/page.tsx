"use client";

import { Suspense, useEffect, useState } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import Box from "@mui/material/Box";
import Container from "@mui/material/Container";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import CircularProgress from "@mui/material/CircularProgress";
import ArrowForwardIcon from "@mui/icons-material/ArrowForward";
import BoltOutlinedIcon from "@mui/icons-material/BoltOutlined";
import ShieldOutlinedIcon from "@mui/icons-material/ShieldOutlined";
import LanguageOutlinedIcon from "@mui/icons-material/LanguageOutlined";
import Link from "next/link";
import AuroraBackground from "@/components/ui/AuroraBackground";
import FadeUp from "@/components/ui/FadeUp";
import GlassCard from "@/components/ui/GlassCard";
import { personaForRoles, personaList, personas } from "@/lib/personas";
import { useAuth } from "@/lib/auth/AuthContext";
import { safeNextPath } from "@/lib/auth/safeNext";
import { useToast } from "@/lib/toast/ToastContext";
import { myGuardianStudents } from "@/lib/api/guardian";
import { clientApiOrigin, currentTenantSlug, setTenantSlug } from "@/lib/api/clientOrigin";
import { getPublicOidcConfig, startOidcLogin, type PublicOidcConfig } from "@/lib/api/oidc";
import { getSetupStatus } from "@/lib/api/setup";
import { isStandaloneMode } from "@/lib/tenant";
import { useClientValue } from "@/lib/useClientValue";

const highlights = [
  { icon: BoltOutlinedIcon, text: "Real-time everything — live classes, grading, attendance" },
  { icon: ShieldOutlinedIcon, text: "Guardian consent, RBAC and audit logging built in" },
  { icon: LanguageOutlinedIcon, text: "Multi-tenant by design — one deploy, every campus" },
];

export default function LandingPage() {
  return (
    <Suspense fallback={null}>
      <LandingPageContent />
    </Suspense>
  );
}

function LandingPageContent() {
  const { login, completeTwoFactor, status } = useAuth();
  const { showToast } = useToast();
  const router = useRouter();
  const searchParams = useSearchParams();
  // What's typed, once anything is; until then `?tenant=` (middleware.ts
  // also pins it in a cookie), else the organisation this browser last
  // signed in to.
  const [typedOrganisation, setOrganisation] = useState<string | null>(null);
  const savedOrganisation = useClientValue(() => currentTenantSlug() ?? "", "");
  const organisation = typedOrganisation ?? searchParams.get("tenant") ?? savedOrganisation;
  const [loginValue, setLoginValue] = useState("");
  const [password, setPassword] = useState("");
  const [twoFactorChallenge, setTwoFactorChallenge] = useState<string | null>(null);
  const [twoFactorCode, setTwoFactorCode] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [oidcConfig, setOidcConfig] = useState<PublicOidcConfig | null>(null);
  const [ssoStarting, setSsoStarting] = useState(false);

  const standalone = isStandaloneMode();
  const submitting = status === "authenticating";

  useEffect(() => {
    if (!standalone) return;
    let active = true;
    getSetupStatus(clientApiOrigin())
      .then((res) => {
        if (active && res.mode === "standalone" && !res.initialized) {
          router.replace("/setup");
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [standalone, router]);

  useEffect(() => {
    const slug = organisation.trim().toLowerCase();
    if (!standalone && !slug) {
      setOidcConfig(null);
      return;
    }
    if (!standalone && slug) {
      setTenantSlug(slug);
    }
    let active = true;
    getPublicOidcConfig(clientApiOrigin())
      .then((cfg) => {
        if (active) setOidcConfig(cfg.enabled ? cfg : null);
      })
      .catch(() => {
        if (active) setOidcConfig(null);
      });
    return () => {
      active = false;
    };
  }, [standalone, organisation]);

  async function handleSsoLogin() {
    setError(null);
    if (!standalone) {
      const slug = organisation.trim().toLowerCase();
      if (!slug) {
        setError("Enter your organisation's address.");
        return;
      }
      setTenantSlug(slug);
    }
    setSsoStarting(true);
    try {
      const res = await startOidcLogin(clientApiOrigin());
      window.location.assign(res.authorization_url);
    } catch {
      setError("Could not start SSO sign-in. Try password sign-in instead.");
      setSsoStarting(false);
    }
  }

  async function finishSignIn(me: { display_name: string; roles: string[] }, accessToken: string) {
    showToast(`Welcome back, ${me.display_name}.`, "success");
    let hasLinkedStudents = false;
    if (personaForRoles(me.roles) === "students") {
      hasLinkedStudents = await myGuardianStudents(clientApiOrigin(), accessToken)
        .then((students) => students.length > 0)
        .catch(() => false);
    }
    const persona = personas[personaForRoles(me.roles, hasLinkedStudents)];
    router.refresh();
    router.push(safeNextPath(searchParams.get("next"), persona.nav[0].href));
  }

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    setError(null);
    if (twoFactorChallenge) {
      const result = await completeTwoFactor(twoFactorChallenge, twoFactorCode.trim());
      if (result.kind === "error") {
        setError(result.message);
        return;
      }
      if (result.kind === "signed-in") {
        await finishSignIn(result.me, result.accessToken);
      }
      return;
    }
    if (!standalone) {
      const slug = organisation.trim().toLowerCase();
      if (!slug) {
        setError("Enter your organisation's address.");
        return;
      }
      setTenantSlug(slug);
    }
    const result = await login(loginValue, password);
    if (result.kind === "error") {
      setError(result.message);
      return;
    }
    if (result.kind === "two-factor") {
      setTwoFactorChallenge(result.challenge.challenge);
      setTwoFactorCode("");
      return;
    }
    await finishSignIn(result.me, result.accessToken);
  }

  return (
    <Box sx={{ minHeight: "100dvh", position: "relative", overflow: "hidden" }}>
      <AuroraBackground />

      <Container maxWidth="lg" sx={{ py: { xs: 6, md: 10 } }}>
        <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: { xs: 6, md: 10 } }}>
          <Stack direction="row" alignItems="center" spacing={1.5}>
            <Box
              sx={{
                width: 36,
                height: 36,
                borderRadius: "10px",
                display: "grid",
                placeItems: "center",
                background: "linear-gradient(135deg, #6366F1, #22D3EE)",
                boxShadow: "0 8px 20px -6px rgba(99,102,241,0.6)",
              }}
            >
              <Typography sx={{ fontWeight: 800, fontSize: 16, color: "#fff" }}>M</Typography>
            </Box>
            <Typography component="span" variant="h6" sx={{ fontWeight: 700 }}>
              Modern LMS
            </Typography>
          </Stack>
          <Chip
            size="small"
            label="Next.js · TypeScript · MUI preview"
            variant="outlined"
            sx={{ borderColor: "divider", color: "text.secondary" }}
          />
        </Stack>

        <Stack
          component="main"
          direction={{ xs: "column", md: "row" }}
          spacing={{ xs: 6, md: 4 }}
          alignItems={{ xs: "stretch", md: "center" }}
        >
          {/* Hero */}
          <Stack spacing={3.5} sx={{ flex: 1.1 }}>
            <FadeUp>
              <Chip
                size="small"
                label="Next.js · TypeScript · MUI"
                sx={{
                  bgcolor: "rgba(99,102,241,0.14)",
                  color: "#A5B4FC",
                  fontWeight: 600,
                  border: "1px solid rgba(99,102,241,0.3)",
                }}
              />
            </FadeUp>

            <FadeUp delay={0.08}>
              <Typography
                component="h1"
                variant="h2"
                sx={{
                  fontSize: { xs: 40, md: 56 },
                  lineHeight: 1.05,
                  background: "linear-gradient(135deg, #fff 30%, #A5B4FC 70%, #67E8F9 100%)",
                  WebkitBackgroundClip: "text",
                  backgroundClip: "text",
                  color: "transparent",
                }}
              >
                Run your whole school from one console.
              </Typography>
            </FadeUp>

            <FadeUp delay={0.16}>
              <Typography variant="body1" color="text.secondary" sx={{ fontSize: 18, maxWidth: 480 }}>
                Provisioning, organizations, students and staff — one fast,
                real-time workspace talking directly to the same backend
                that powers the rest of Modern LMS.
              </Typography>
            </FadeUp>

            <FadeUp delay={0.24}>
              <Stack spacing={1.5}>
                {highlights.map((h) => {
                  const Icon = h.icon;
                  return (
                    <Stack key={h.text} direction="row" spacing={1.5} alignItems="center">
                      <Box
                        sx={{
                          width: 30,
                          height: 30,
                          borderRadius: "9px",
                          display: "grid",
                          placeItems: "center",
                          bgcolor: "rgba(99,102,241,0.12)",
                          color: "primary.main",
                          flexShrink: 0,
                        }}
                      >
                        <Icon sx={{ fontSize: 16 }} />
                      </Box>
                      <Typography variant="body2" color="text.secondary">
                        {h.text}
                      </Typography>
                    </Stack>
                  );
                })}
              </Stack>
            </FadeUp>
          </Stack>

          {/* Login card */}
          <FadeUp delay={0.1} duration={0.55} distance={24} scale={0.98} sx={{ flex: 1, width: "100%" }}>
            <GlassCard sx={{ p: { xs: 3, md: 4 }, maxWidth: 440, mx: { xs: "auto", md: 0 } }}>
              <Stack spacing={2.5}>
                <Stack spacing={0.5}>
                  <Typography variant="h6" sx={{ fontWeight: 700 }}>
                    Sign in
                  </Typography>
                  <Typography variant="body2" color="text.secondary">
                    Enter your workspace credentials.
                  </Typography>
                </Stack>

                <Box component="form" onSubmit={handleSubmit}>
                  <Stack spacing={2.5}>
                    {twoFactorChallenge ? (
                      <>
                        <Typography variant="body2" color="text.secondary">
                          Enter the 6-digit code from your authenticator app or a recovery code.
                        </Typography>
                        <TextField
                          label="Verification code"
                          placeholder="123456"
                          size="small"
                          fullWidth
                          autoFocus
                          value={twoFactorCode}
                          onChange={(e) => setTwoFactorCode(e.target.value)}
                          disabled={submitting}
                        />
                      </>
                    ) : (
                      <>
                        {!standalone ? (
                          <TextField
                            label="Organisation address"
                            placeholder="your-school"
                            size="small"
                            fullWidth
                            autoComplete="organization"
                            value={organisation}
                            onChange={(e) => setOrganisation(e.target.value)}
                            disabled={submitting}
                            helperText="The address chosen when your organisation signed up"
                          />
                        ) : null}
                        <TextField
                          label="Email or username"
                          size="small"
                          fullWidth
                          autoComplete="username"
                          value={loginValue}
                          onChange={(e) => setLoginValue(e.target.value)}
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
                      </>
                    )}

                    {error ? (
                      <Typography variant="caption" color="error" sx={{ textAlign: "center" }}>
                        {error}
                      </Typography>
                    ) : null}

                    <Button
                      type="submit"
                      size="large"
                      fullWidth
                      disabled={
                        submitting ||
                        (twoFactorChallenge
                          ? twoFactorCode.trim().length < 6
                          : (!standalone && !organisation.trim()) || !loginValue || !password)
                      }
                      endIcon={submitting ? undefined : <ArrowForwardIcon />}
                      sx={{
                        background: "linear-gradient(135deg, #6366F1, #22D3EE)",
                        color: "#fff",
                        "&:hover": { background: "linear-gradient(135deg, #5457d6, #1ec0d9)" },
                      }}
                    >
                      {submitting ? (
                        <CircularProgress size={22} sx={{ color: "#fff" }} />
                      ) : twoFactorChallenge ? (
                        "Verify & sign in"
                      ) : (
                        "Continue"
                      )}
                    </Button>

                    {twoFactorChallenge ? (
                      <Button
                        type="button"
                        variant="text"
                        size="small"
                        onClick={() => {
                          setTwoFactorChallenge(null);
                          setTwoFactorCode("");
                          setError(null);
                        }}
                      >
                        Back to password sign-in
                      </Button>
                    ) : null}

                    {!twoFactorChallenge && oidcConfig?.enabled ? (
                      <Button
                        type="button"
                        variant="outlined"
                        size="large"
                        fullWidth
                        disabled={submitting || ssoStarting}
                        onClick={handleSsoLogin}
                      >
                        {ssoStarting
                          ? "Redirecting…"
                          : `Sign in with ${oidcConfig.display_name || "SSO"}`}
                      </Button>
                    ) : null}
                  </Stack>
                </Box>

                {!standalone ? (
                  <Typography variant="body2" color="text.secondary" sx={{ textAlign: "center" }}>
                    New to Modern LMS? <Link href="/signup">Create an organisation</Link>
                  </Typography>
                ) : null}

                <Typography variant="caption" color="text.secondary" sx={{ textAlign: "center" }}>
                  Signs in against the real backend —
                  or use a persona below to preview its dashboard on mock
                  data.
                </Typography>

                <Divider sx={{ "&::before, &::after": { borderColor: "divider" } }}>
                  <Typography variant="caption" color="text.secondary">
                    PREVIEW A PERSONA
                  </Typography>
                </Divider>

                <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap justifyContent="center">
                  {personaList
                    .filter((p) => !standalone || p.key !== "provisioner")
                    .map((p) => {
                    const Icon = p.icon;
                    const href = p.key === "provisioner" ? "/platform-login" : p.nav[0].href;
                    return (
                      // No prefetch: before sign-in, middleware answers a
                      // protected route with a redirect to "/", and Next
                      // would cache that redirect and replay it right after
                      // a successful sign-in.
                      <Link key={p.key} href={href} prefetch={false} style={{ textDecoration: "none" }}>
                        <Chip
                          icon={<Icon sx={{ fontSize: 16 }} />}
                          label={p.label}
                          clickable
                          sx={{
                            fontWeight: 600,
                            border: "1px solid",
                            borderColor: `${p.accent}40`,
                            color: p.accent,
                            bgcolor: `${p.accent}14`,
                            "&:hover": { bgcolor: `${p.accent}26` },
                          }}
                        />
                      </Link>
                    );
                  })}
                </Stack>
              </Stack>
            </GlassCard>
          </FadeUp>
        </Stack>
      </Container>
    </Box>
  );
}
