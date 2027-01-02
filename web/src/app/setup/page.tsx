"use client";

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Container from "@mui/material/Container";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import AuroraBackground from "@/components/ui/AuroraBackground";
import GlassCard from "@/components/ui/GlassCard";
import { clientApiOrigin, setTenantSlug } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { completeStandaloneSetup, getSetupStatus, type SetupStatus } from "@/lib/api/setup";
import { useToast } from "@/lib/toast/ToastContext";

export default function StandaloneSetupPage() {
  const router = useRouter();
  const { showToast } = useToast();

  const [status, setStatus] = useState<SetupStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [orgName, setOrgName] = useState("");
  const [orgKind, setOrgKind] = useState<"school" | "college" | "university">("school");
  const [countryCode, setCountryCode] = useState("US");
  const [timezone, setTimezone] = useState(
    () => (typeof Intl !== "undefined" ? Intl.DateTimeFormat().resolvedOptions().timeZone : "UTC") || "UTC",
  );
  const [ownerName, setOwnerName] = useState("");
  const [ownerEmail, setOwnerEmail] = useState("");
  const [ownerPassword, setOwnerPassword] = useState("");
  const [setupToken, setSetupToken] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    getSetupStatus(clientApiOrigin())
      .then((res) => {
        if (!active) return;
        if (res.mode !== "standalone" || res.initialized) {
          router.replace("/");
          return;
        }
        setStatus(res);
      })
      .catch(() => {
        if (active) setError("Could not reach the backend API to check setup status.");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [router]);

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    setError(null);
    setSubmitting(true);
    try {
      const created = await completeStandaloneSetup(clientApiOrigin(), {
        org_name: orgName.trim(),
        org_kind: orgKind,
        country_code: countryCode.trim().toUpperCase(),
        timezone: timezone.trim() || "UTC",
        default_locale: "en",
        owner_name: ownerName.trim(),
        owner_email: ownerEmail.trim(),
        owner_password: ownerPassword,
        setup_token: setupToken.trim() || undefined,
      });
      setTenantSlug(created.slug);
      showToast(`${created.org_name} is ready. Sign in with your owner account.`, "success");
      router.replace("/");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Initial setup failed.");
    } finally {
      setSubmitting(false);
    }
  }

  if (loading) {
    return (
      <Stack sx={{ minHeight: "100dvh", alignItems: "center", justifyContent: "center" }}>
        <CircularProgress />
      </Stack>
    );
  }

  return (
    <Box component="main" sx={{ minHeight: "100dvh", position: "relative", overflow: "hidden" }}>
      <AuroraBackground />
      <Container maxWidth="sm" sx={{ py: { xs: 6, md: 10 } }}>
        <GlassCard sx={{ p: { xs: 3, md: 4 } }}>
          <Stack spacing={2.5}>
            <Stack spacing={0.5}>
              <Typography component="h1" variant="h5" sx={{ fontWeight: 800 }}>
                Set up your Modern LMS instance
              </Typography>
              <Typography variant="body2" color="text.secondary">
                Configure your institution and create the primary administrator account. Once
                completed, this setup page is permanently locked.
              </Typography>
            </Stack>

            <Box component="form" onSubmit={handleSubmit}>
              <Stack spacing={2}>
                <TextField
                  label="Institution name"
                  placeholder="Al-Noor Academy"
                  size="small"
                  fullWidth
                  required
                  value={orgName}
                  onChange={(e) => setOrgName(e.target.value)}
                  disabled={submitting}
                />
                <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
                  <TextField
                    select
                    label="Institution type"
                    size="small"
                    fullWidth
                    value={orgKind}
                    onChange={(e) =>
                      setOrgKind(e.target.value as "school" | "college" | "university")
                    }
                    disabled={submitting}
                  >
                    <MenuItem value="school">School</MenuItem>
                    <MenuItem value="college">College</MenuItem>
                    <MenuItem value="university">University</MenuItem>
                  </TextField>
                  <TextField
                    label="Country code (ISO-2)"
                    placeholder="US"
                    size="small"
                    fullWidth
                    required
                    inputProps={{ maxLength: 2 }}
                    value={countryCode}
                    onChange={(e) => setCountryCode(e.target.value.toUpperCase())}
                    disabled={submitting}
                  />
                </Stack>
                <TextField
                  label="Timezone"
                  placeholder="UTC"
                  size="small"
                  fullWidth
                  required
                  value={timezone}
                  onChange={(e) => setTimezone(e.target.value)}
                  disabled={submitting}
                />
                <TextField
                  label="Administrator name"
                  placeholder="Principal Admin"
                  size="small"
                  fullWidth
                  required
                  value={ownerName}
                  onChange={(e) => setOwnerName(e.target.value)}
                  disabled={submitting}
                />
                <TextField
                  label="Administrator email"
                  type="email"
                  placeholder="admin@school.edu"
                  size="small"
                  fullWidth
                  required
                  value={ownerEmail}
                  onChange={(e) => setOwnerEmail(e.target.value)}
                  disabled={submitting}
                />
                <TextField
                  label="Administrator password"
                  type="password"
                  size="small"
                  fullWidth
                  required
                  helperText="At least 8 characters"
                  value={ownerPassword}
                  onChange={(e) => setOwnerPassword(e.target.value)}
                  disabled={submitting}
                />
                {status?.requires_setup_token ? (
                  <TextField
                    label="One-time setup token"
                    size="small"
                    fullWidth
                    required
                    helperText="Check your lms-api startup logs or MLMS_STANDALONE__SETUP_TOKEN"
                    value={setupToken}
                    onChange={(e) => setSetupToken(e.target.value)}
                    disabled={submitting}
                  />
                ) : null}

                {error ? (
                  <Typography variant="caption" color="error" role="alert">
                    {error}
                  </Typography>
                ) : null}

                <Button
                  type="submit"
                  variant="contained"
                  size="large"
                  fullWidth
                  disabled={
                    submitting ||
                    !orgName.trim() ||
                    !ownerName.trim() ||
                    !ownerEmail.trim() ||
                    ownerPassword.length < 8 ||
                    (Boolean(status?.requires_setup_token) && !setupToken.trim())
                  }
                >
                  {submitting ? <CircularProgress size={22} color="inherit" /> : "Complete setup"}
                </Button>
              </Stack>
            </Box>
          </Stack>
        </GlassCard>
      </Container>
    </Box>
  );
}
