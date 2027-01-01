"use client";

import { useState } from "react";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import IconButton from "@mui/material/IconButton";
import Tooltip from "@mui/material/Tooltip";
import DarkModeOutlinedIcon from "@mui/icons-material/DarkModeOutlined";
import LightModeOutlinedIcon from "@mui/icons-material/LightModeOutlined";
import NotificationsNoneOutlinedIcon from "@mui/icons-material/NotificationsNoneOutlined";
import PhotoCameraOutlinedIcon from "@mui/icons-material/PhotoCameraOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import UserAvatar from "@/components/ui/UserAvatar";
import { useColorMode } from "@/theme/ThemeRegistry";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { deleteMyAvatar, resizeAvatarImage, uploadMyAvatar } from "@/lib/api/avatar";
import { ApiError } from "@/lib/api/http";
import type { Persona } from "@/lib/personas";

export default function Topbar({ persona, title }: { persona: Persona; title: string }) {
  const { mode, toggle } = useColorMode();
  const { me, accessToken } = useAuth();
  const { showToast } = useToast();
  const [photoDialogOpen, setPhotoDialogOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [avatarVersion, setAvatarVersion] = useState(0);

  async function handleFileSelect(event: React.ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (!file || !accessToken) return;
    setBusy(true);
    try {
      const resized = await resizeAvatarImage(file, 256);
      await uploadMyAvatar(clientApiOrigin(), accessToken, resized);
      setAvatarVersion((v) => v + 1);
      showToast("Profile photo updated.", "success");
      setPhotoDialogOpen(false);
    } catch (error) {
      showToast(
        error instanceof ApiError || error instanceof Error
          ? error.message
          : "Could not upload profile photo.",
        "error",
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleRemovePhoto() {
    if (!accessToken) return;
    setBusy(true);
    try {
      await deleteMyAvatar(clientApiOrigin(), accessToken);
      setAvatarVersion((v) => v + 1);
      showToast("Profile photo removed.", "success");
      setPhotoDialogOpen(false);
    } catch (error) {
      showToast(
        error instanceof ApiError ? error.message : "Could not remove profile photo.",
        "error",
      );
    } finally {
      setBusy(false);
    }
  }

  const displayName = me?.display_name ?? persona.label;

  return (
    <Stack
      component="header"
      direction="row"
      alignItems="center"
      justifyContent="space-between"
      sx={(theme) => ({
        px: { xs: 2, md: 3 },
        py: 1.75,
        borderBottom: "1px solid",
        borderColor: theme.palette.divider,
        background: theme.palette.mode === "dark" ? "rgba(10,11,16,0.35)" : "rgba(255,255,255,0.45)",
        backdropFilter: "blur(16px)",
        position: "sticky",
        top: 0,
        zIndex: 10,
      })}
    >
      <Stack>
        <Typography component="h1" variant="h6" sx={{ fontWeight: 700 }}>
          {title}
        </Typography>
        <Typography variant="caption" color="text.secondary">
          {persona.label} workspace
        </Typography>
      </Stack>

      <Stack direction="row" alignItems="center" spacing={1}>
        <Tooltip title="Notifications">
          <IconButton size="small" aria-label="Notifications">
            <NotificationsNoneOutlinedIcon fontSize="small" />
          </IconButton>
        </Tooltip>
        <Tooltip title={mode === "dark" ? "Switch to light mode" : "Switch to dark mode"}>
          <IconButton
            size="small"
            aria-label={mode === "dark" ? "Switch to light mode" : "Switch to dark mode"}
            onClick={toggle}
          >
            {mode === "dark" ? (
              <LightModeOutlinedIcon fontSize="small" />
            ) : (
              <DarkModeOutlinedIcon fontSize="small" />
            )}
          </IconButton>
        </Tooltip>
        <Box sx={{ width: 1, height: 24, bgcolor: "divider", mx: 0.5 }} />
        <Tooltip title={accessToken ? "Profile photo" : displayName}>
          <IconButton
            size="small"
            aria-label="Profile photo"
            onClick={() => {
              if (accessToken) setPhotoDialogOpen(true);
            }}
            sx={{ p: 0 }}
          >
            <UserAvatar
              userId={me?.id}
              name={displayName}
              size={34}
              version={avatarVersion}
              sx={{
                background: `linear-gradient(135deg, ${persona.accent}, #6366F1)`,
              }}
            />
          </IconButton>
        </Tooltip>
      </Stack>

      <Dialog open={photoDialogOpen} onClose={() => setPhotoDialogOpen(false)} maxWidth="xs" fullWidth>
        <DialogTitle>Profile photo</DialogTitle>
        <DialogContent>
          <Stack spacing={2} alignItems="center" sx={{ pt: 1 }}>
            <UserAvatar
              userId={me?.id}
              name={displayName}
              size={96}
              version={avatarVersion}
              sx={{
                background: `linear-gradient(135deg, ${persona.accent}, #6366F1)`,
              }}
            />
            <Typography variant="body2" color="text.secondary" align="center">
              Upload a JPEG, PNG, or WebP photo (resized to 256×256, max 2 MB).
            </Typography>
            <Stack direction="row" spacing={1}>
              <Button
                component="label"
                variant="contained"
                size="small"
                startIcon={<PhotoCameraOutlinedIcon />}
                disabled={busy}
              >
                {busy ? "Uploading…" : "Upload photo"}
                <input
                  type="file"
                  accept="image/jpeg,image/png,image/webp"
                  hidden
                  onChange={handleFileSelect}
                />
              </Button>
              <Button
                variant="outlined"
                color="error"
                size="small"
                startIcon={<DeleteOutlineOutlinedIcon />}
                disabled={busy}
                onClick={handleRemovePhoto}
              >
                Remove
              </Button>
            </Stack>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setPhotoDialogOpen(false)}>Close</Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
