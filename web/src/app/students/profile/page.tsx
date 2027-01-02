"use client";

import { useState } from "react";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import PhotoCameraOutlinedIcon from "@mui/icons-material/PhotoCameraOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GlassCard from "@/components/ui/GlassCard";
import UserAvatar from "@/components/ui/UserAvatar";
import TwoFactorSettingsSection from "@/components/settings/TwoFactorSettingsSection";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { deleteMyAvatar, resizeAvatarImage, uploadMyAvatar } from "@/lib/api/avatar";

export default function StudentProfilePage() {
  const { accessToken, me } = useAuth();
  const { showToast } = useToast();
  const [avatarVersion, setAvatarVersion] = useState(0);
  const [busy, setBusy] = useState(false);

  async function handleFileChange(file: File | null) {
    if (!file || !accessToken) return;
    setBusy(true);
    try {
      const resized = await resizeAvatarImage(file);
      await uploadMyAvatar(clientApiOrigin(), accessToken, resized);
      setAvatarVersion((v) => v + 1);
      showToast("Profile photo updated.", "success");
    } catch (err) {
      showToast(
        err instanceof ApiError || err instanceof Error
          ? err.message
          : "Could not upload profile photo.",
        "error",
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleRemoveAvatar() {
    if (!accessToken) return;
    setBusy(true);
    try {
      await deleteMyAvatar(clientApiOrigin(), accessToken);
      setAvatarVersion((v) => v + 1);
      showToast("Profile photo removed.", "info");
    } catch (err) {
      showToast(
        err instanceof ApiError ? err.message : "Could not remove profile photo.",
        "error",
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Profile &amp; security
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Manage your profile photo, account details, and two-factor authentication.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Stack
          direction={{ xs: "column", sm: "row" }}
          spacing={3}
          alignItems={{ xs: "flex-start", sm: "center" }}
          justifyContent="space-between"
        >
          <Stack direction="row" spacing={2.5} alignItems="center">
            <UserAvatar
              userId={me?.id}
              name={me?.display_name ?? "Student"}
              size={72}
              version={avatarVersion}
            />
            <Stack spacing={0.5}>
              <Typography variant="h6" sx={{ fontWeight: 700 }}>
                {me?.display_name ?? "Student"}
              </Typography>
              <Typography variant="body2" color="text.secondary">
                {me?.email ?? "No email set"}
              </Typography>
              <Stack direction="row" spacing={0.75} flexWrap="wrap" useFlexGap>
                {(me?.roles ?? []).map((role) => (
                  <Chip key={role} size="small" label={role} variant="outlined" />
                ))}
              </Stack>
            </Stack>
          </Stack>

          <Stack direction="row" spacing={1}>
            <Button
              component="label"
              variant="contained"
              size="small"
              disabled={busy}
              startIcon={<PhotoCameraOutlinedIcon />}
            >
              Upload photo
              <input
                type="file"
                accept="image/png,image/jpeg,image/webp"
                hidden
                onChange={(e) => {
                  handleFileChange(e.target.files?.[0] ?? null);
                  e.target.value = "";
                }}
              />
            </Button>
            <Button
              variant="outlined"
              color="error"
              size="small"
              disabled={busy}
              startIcon={<DeleteOutlineIcon />}
              onClick={handleRemoveAvatar}
            >
              Remove
            </Button>
          </Stack>
        </Stack>
      </GlassCard>

      <TwoFactorSettingsSection />
    </Stack>
  );
}
