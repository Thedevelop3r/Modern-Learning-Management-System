"use client";

import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import FormControlLabel from "@mui/material/FormControlLabel";
import Stack from "@mui/material/Stack";
import Switch from "@mui/material/Switch";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { getOidcSettings, updateOidcSettings } from "@/lib/api/oidc";
import { useToast } from "@/lib/toast/ToastContext";

export default function OidcSettingsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const query = useQuery({
    queryKey: ["oidc-settings", accessToken],
    queryFn: () => getOidcSettings(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const [enabled, setEnabled] = useState(false);
  const [displayName, setDisplayName] = useState("Single Sign-On");
  const [issuerUrl, setIssuerUrl] = useState("");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [redirectUri, setRedirectUri] = useState("");

  useEffect(() => {
    if (!query.data) return;
    setEnabled(query.data.enabled);
    setDisplayName(query.data.display_name || "Single Sign-On");
    setIssuerUrl(query.data.issuer_url || "");
    setClientId(query.data.client_id || "");
    setRedirectUri(
      query.data.redirect_uri ||
        (typeof window !== "undefined" ? `${window.location.origin}/` : ""),
    );
    setClientSecret("");
  }, [query.data]);

  const saveMutation = useMutation({
    mutationFn: () =>
      updateOidcSettings(clientApiOrigin(), accessToken as string, {
        enabled,
        display_name: displayName.trim() || "Single Sign-On",
        issuer_url: issuerUrl.trim(),
        client_id: clientId.trim(),
        client_secret: clientSecret.trim() ? clientSecret.trim() : undefined,
        redirect_uri: redirectUri.trim(),
      }),
    onSuccess: (updated) => {
      queryClient.setQueryData(["oidc-settings", accessToken], updated);
      setClientSecret("");
      showToast("OIDC SSO settings saved.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not save OIDC settings.", "error");
    },
  });

  return (
    <GlassCard sx={{ p: 3 }}>
      <Stack spacing={2.5}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1}>
          <Stack spacing={0.25}>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Single Sign-On (OpenID Connect)
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Connect Google Workspace, Microsoft 365, Keycloak, or any OIDC identity provider.
              Password sign-in remains available as a fallback.
            </Typography>
          </Stack>
          <FormControlLabel
            control={
              <Switch
                checked={enabled}
                onChange={(e) => setEnabled(e.target.checked)}
                disabled={query.isLoading || saveMutation.isPending}
              />
            }
            label={enabled ? "Enabled" : "Disabled"}
          />
        </Stack>

        {query.isLoading ? (
          <Stack sx={{ py: 3, alignItems: "center" }}>
            <CircularProgress size={24} />
          </Stack>
        ) : (
          <Box
            component="form"
            onSubmit={(e) => {
              e.preventDefault();
              saveMutation.mutate();
            }}
          >
            <Stack spacing={2}>
              <TextField
                label="Button label"
                placeholder="Sign in with Google Workspace"
                size="small"
                fullWidth
                value={displayName}
                onChange={(e) => setDisplayName(e.target.value)}
                disabled={saveMutation.isPending}
              />
              <TextField
                label="Issuer URL"
                placeholder="https://accounts.google.com"
                size="small"
                fullWidth
                value={issuerUrl}
                onChange={(e) => setIssuerUrl(e.target.value)}
                disabled={saveMutation.isPending}
                helperText="Base URL serving /.well-known/openid-configuration"
              />
              <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
                <TextField
                  label="Client ID"
                  size="small"
                  fullWidth
                  value={clientId}
                  onChange={(e) => setClientId(e.target.value)}
                  disabled={saveMutation.isPending}
                />
                <TextField
                  label="Client secret"
                  type="password"
                  size="small"
                  fullWidth
                  value={clientSecret}
                  onChange={(e) => setClientSecret(e.target.value)}
                  disabled={saveMutation.isPending}
                  helperText={
                    query.data?.has_client_secret
                      ? "Stored securely. Leave blank to keep existing secret."
                      : "Optional for public PKCE clients."
                  }
                />
              </Stack>
              <TextField
                label="Redirect URI"
                placeholder="https://lms.school.edu/"
                size="small"
                fullWidth
                value={redirectUri}
                onChange={(e) => setRedirectUri(e.target.value)}
                disabled={saveMutation.isPending}
              />
              <Stack direction="row" justifyContent="flex-end">
                <Button
                  type="submit"
                  variant="contained"
                  disabled={saveMutation.isPending || (enabled && (!issuerUrl.trim() || !clientId.trim()))}
                >
                  {saveMutation.isPending ? "Saving…" : "Save SSO settings"}
                </Button>
              </Stack>
            </Stack>
          </Box>
        )}
      </Stack>
    </GlassCard>
  );
}
