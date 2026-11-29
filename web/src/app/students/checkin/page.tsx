"use client";

import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { checkIn } from "@/lib/api/checkin";
import { ApiError } from "@/lib/api/http";

export default function StudentCheckinPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [code, setCode] = useState("");

  const checkInMutation = useMutation({
    mutationFn: () => checkIn(clientApiOrigin(), accessToken as string, { code }),
    onSuccess: (result) => {
      showToast(`Marked present for ${result.session_date}.`, "success");
      setCode("");
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not check in with this code.", "error");
    },
  });

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Check in
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Scan your teacher&apos;s QR code with any camera app, or type the code it shows here.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 }, maxWidth: 420 }}>
        <Stack spacing={2}>
          <TextField
            label="Check-in code"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            fullWidth
            size="small"
          />
          <Button
            variant="contained"
            disabled={!code || checkInMutation.isPending}
            onClick={() => checkInMutation.mutate()}
          >
            Check in
          </Button>
        </Stack>
      </GlassCard>
    </Stack>
  );
}
