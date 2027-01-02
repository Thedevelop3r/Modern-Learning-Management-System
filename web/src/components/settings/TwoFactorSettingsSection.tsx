"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import ContentCopyOutlinedIcon from "@mui/icons-material/ContentCopyOutlined";
import SecurityOutlinedIcon from "@mui/icons-material/SecurityOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  confirmTwoFactor,
  disableTwoFactor,
  getTwoFactorStatus,
  regenerateRecoveryCodes,
  setupTwoFactor,
  type TwoFactorSetup,
} from "@/lib/api/twoFactor";
import { useToast } from "@/lib/toast/ToastContext";

export default function TwoFactorSettingsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [setupData, setSetupData] = useState<TwoFactorSetup | null>(null);
  const [confirmCode, setConfirmCode] = useState("");
  const [recoveryCodes, setRecoveryCodes] = useState<string[] | null>(null);
  const [passwordAction, setPasswordAction] = useState<"disable" | "regenerate" | null>(null);
  const [password, setPassword] = useState("");

  const query = useQuery({
    queryKey: ["two-factor-status", accessToken],
    queryFn: () => getTwoFactorStatus(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const setupMutation = useMutation({
    mutationFn: () => setupTwoFactor(clientApiOrigin(), accessToken as string),
    onSuccess: (data) => {
      setSetupData(data);
      setConfirmCode("");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not start 2FA setup.", "error");
    },
  });

  const confirmMutation = useMutation({
    mutationFn: () => confirmTwoFactor(clientApiOrigin(), accessToken as string, confirmCode.trim()),
    onSuccess: (res) => {
      setSetupData(null);
      setConfirmCode("");
      setRecoveryCodes(res.recovery_codes);
      queryClient.invalidateQueries({ queryKey: ["two-factor-status"] });
      showToast("Two-factor authentication enabled.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Invalid verification code.", "error");
    },
  });

  const disableMutation = useMutation({
    mutationFn: () => disableTwoFactor(clientApiOrigin(), accessToken as string, password),
    onSuccess: () => {
      setPasswordAction(null);
      setPassword("");
      queryClient.invalidateQueries({ queryKey: ["two-factor-status"] });
      showToast("Two-factor authentication disabled.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not disable 2FA.", "error");
    },
  });

  const regenerateMutation = useMutation({
    mutationFn: () => regenerateRecoveryCodes(clientApiOrigin(), accessToken as string, password),
    onSuccess: (res) => {
      setPasswordAction(null);
      setPassword("");
      setRecoveryCodes(res.recovery_codes);
      queryClient.invalidateQueries({ queryKey: ["two-factor-status"] });
      showToast("New recovery codes generated.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not regenerate codes.", "error");
    },
  });

  return (
    <GlassCard sx={{ p: 3 }}>
      <Stack spacing={2}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1}>
          <Stack spacing={0.25}>
            <Stack direction="row" spacing={1} alignItems="center">
              <SecurityOutlinedIcon fontSize="small" color="primary" />
              <Typography variant="h6" sx={{ fontWeight: 700 }}>
                Two-factor authentication (TOTP)
              </Typography>
              {query.data ? (
                <Chip
                  size="small"
                  color={query.data.enabled ? "success" : query.data.required ? "warning" : "default"}
                  label={
                    query.data.enabled
                      ? "Enabled"
                      : query.data.required
                        ? "Required for your role"
                        : "Off"
                  }
                />
              ) : null}
            </Stack>
            <Typography variant="body2" color="text.secondary">
              Protect administrator and staff accounts with a 6-digit authenticator app code and
              single-use recovery codes.
            </Typography>
          </Stack>
        </Stack>

        {query.isLoading ? (
          <Stack sx={{ py: 2, alignItems: "center" }}>
            <CircularProgress size={22} />
          </Stack>
        ) : query.data?.enabled ? (
          <Stack direction={{ xs: "column", sm: "row" }} spacing={1.5} alignItems={{ sm: "center" }}>
            <Typography variant="body2" color="text.secondary">
              Recovery codes remaining: <strong>{query.data.recovery_codes_left}</strong>
            </Typography>
            <Button
              size="small"
              variant="outlined"
              onClick={() => {
                setPassword("");
                setPasswordAction("regenerate");
              }}
            >
              Regenerate recovery codes
            </Button>
            <Button
              size="small"
              color="error"
              variant="outlined"
              onClick={() => {
                setPassword("");
                setPasswordAction("disable");
              }}
            >
              Disable 2FA
            </Button>
          </Stack>
        ) : (
          <Box>
            <Button
              variant="contained"
              size="small"
              disabled={setupMutation.isPending}
              onClick={() => setupMutation.mutate()}
            >
              {setupMutation.isPending ? "Preparing…" : "Set up authenticator app"}
            </Button>
          </Box>
        )}
      </Stack>

      <Dialog open={!!setupData} onClose={() => setSetupData(null)} maxWidth="sm" fullWidth>
        <DialogTitle>Set up two-factor authentication</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <Typography variant="body2" color="text.secondary">
              Add this secret key or otpauth URI to your authenticator app (Google Authenticator,
              1Password, Bitwarden, or Authy), then enter the 6-digit code below.
            </Typography>
            <TextField
              label="Manual setup key (Base32)"
              size="small"
              fullWidth
              value={setupData?.secret ?? ""}
              InputProps={{ readOnly: true }}
            />
            <TextField
              label="otpauth URI"
              size="small"
              fullWidth
              value={setupData?.otpauth_uri ?? ""}
              InputProps={{ readOnly: true }}
            />
            <TextField
              label="6-digit verification code"
              placeholder="123456"
              size="small"
              fullWidth
              value={confirmCode}
              onChange={(e) => setConfirmCode(e.target.value)}
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setSetupData(null)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={confirmMutation.isPending || confirmCode.trim().length < 6}
            onClick={() => confirmMutation.mutate()}
          >
            {confirmMutation.isPending ? "Verifying…" : "Verify and enable"}
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog open={!!recoveryCodes} onClose={() => setRecoveryCodes(null)} maxWidth="xs" fullWidth>
        <DialogTitle>Save your recovery codes</DialogTitle>
        <DialogContent>
          <Stack spacing={1.5} sx={{ mt: 1 }}>
            <Typography variant="body2" color="text.secondary">
              Store these single-use recovery codes in a safe place. They will not be shown again.
            </Typography>
            <Box
              sx={{
                p: 2,
                borderRadius: 1.5,
                bgcolor: "action.hover",
                fontFamily: "monospace",
                fontSize: 13,
                display: "grid",
                gridTemplateColumns: "1fr 1fr",
                gap: 1,
              }}
            >
              {recoveryCodes?.map((code) => (
                <span key={code}>{code}</span>
              ))}
            </Box>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button
            startIcon={<ContentCopyOutlinedIcon fontSize="small" />}
            onClick={() => {
              if (recoveryCodes) {
                void navigator.clipboard.writeText(recoveryCodes.join("\n"));
                showToast("Recovery codes copied.", "success");
              }
            }}
          >
            Copy all
          </Button>
          <Button variant="contained" onClick={() => setRecoveryCodes(null)}>
            Done
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog open={!!passwordAction} onClose={() => setPasswordAction(null)} maxWidth="xs" fullWidth>
        <DialogTitle>
          {passwordAction === "disable"
            ? "Disable two-factor authentication"
            : "Regenerate recovery codes"}
        </DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <Typography variant="body2" color="text.secondary">
              Confirm your current password to continue.
            </Typography>
            <TextField
              label="Current password"
              type="password"
              size="small"
              fullWidth
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setPasswordAction(null)}>Cancel</Button>
          <Button
            variant="contained"
            color={passwordAction === "disable" ? "error" : "primary"}
            disabled={!password || disableMutation.isPending || regenerateMutation.isPending}
            onClick={() =>
              passwordAction === "disable"
                ? disableMutation.mutate()
                : regenerateMutation.mutate()
            }
          >
            Confirm
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}
