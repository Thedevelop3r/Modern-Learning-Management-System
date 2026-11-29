"use client";

import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createCheckinSession } from "@/lib/api/checkin";
import { ApiError } from "@/lib/api/http";
import type { CheckinSession } from "@/lib/api/types";

function todayIsoDate(): string {
  return new Date().toISOString().slice(0, 10);
}

export default function CheckinSessionDialog({
  sectionId,
  sectionLabel,
  onClose,
}: {
  sectionId: string;
  sectionLabel: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [sessionDate, setSessionDate] = useState(todayIsoDate());
  const [session, setSession] = useState<CheckinSession | null>(null);
  const [imageUrl, setImageUrl] = useState<string | null>(null);

  const generateMutation = useMutation({
    mutationFn: () =>
      createCheckinSession(clientApiOrigin(), accessToken as string, sectionId, {
        session_date: sessionDate,
      }),
    onSuccess: (result) => {
      if (imageUrl) URL.revokeObjectURL(imageUrl);
      setSession(result);
      setImageUrl(URL.createObjectURL(result.png));
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not start a check-in session.",
        "error",
      );
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>{sectionLabel} — check-in</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }} alignItems="center">
          <TextField
            label="Session date"
            type="date"
            value={sessionDate}
            onChange={(e) => setSessionDate(e.target.value)}
            InputLabelProps={{ shrink: true }}
            fullWidth
            size="small"
          />
          <Button
            variant="contained"
            disabled={generateMutation.isPending}
            onClick={() => generateMutation.mutate()}
          >
            Generate QR code
          </Button>
          {imageUrl ? (
            <Stack spacing={1} alignItems="center">
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img src={imageUrl} alt="Check-in QR code" width={220} height={220} />
              <Typography variant="body2" color="text.secondary">
                Code: <strong>{session?.code}</strong>
              </Typography>
              <Typography variant="caption" color="text.secondary">
                Expires at {session?.expiresAt}. Students can also type the code manually.
              </Typography>
            </Stack>
          ) : null}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}
