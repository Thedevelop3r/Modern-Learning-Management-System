"use client";

import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  downloadOrganizationExport,
  getRetentionSettings,
  updateRetentionSettings,
} from "@/lib/api/system";
import { useToast } from "@/lib/toast/ToastContext";

export default function RetentionAndExportSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const query = useQuery({
    queryKey: ["retention-settings", accessToken],
    queryFn: () => getRetentionSettings(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const [recordingsDays, setRecordingsDays] = useState("90");
  const [chatDays, setChatDays] = useState("365");
  const [auditDays, setAuditDays] = useState("730");
  const [exporting, setExporting] = useState(false);

  useEffect(() => {
    if (!query.data) return;
    setRecordingsDays(String(query.data.recordings_days));
    setChatDays(String(query.data.chat_messages_days));
    setAuditDays(String(query.data.audit_log_days));
  }, [query.data]);

  const saveMutation = useMutation({
    mutationFn: () =>
      updateRetentionSettings(clientApiOrigin(), accessToken as string, {
        recordings_days: Math.max(0, Number.parseInt(recordingsDays, 10) || 0),
        chat_messages_days: Math.max(0, Number.parseInt(chatDays, 10) || 0),
        audit_log_days: Math.max(0, Number.parseInt(auditDays, 10) || 0),
      }),
    onSuccess: (updated) => {
      queryClient.setQueryData(["retention-settings", accessToken], updated);
      showToast("Data retention policy updated.", "success");
    },
    onError: (err) => {
      showToast(
        err instanceof ApiError ? err.message : "Could not save retention settings.",
        "error",
      );
    },
  });

  async function handleExport() {
    if (!accessToken) return;
    setExporting(true);
    try {
      await downloadOrganizationExport(clientApiOrigin(), accessToken);
      showToast("Organisation export downloaded.", "success");
    } catch {
      showToast("Could not export organisation data.", "error");
    } finally {
      setExporting(false);
    }
  }

  return (
    <GlassCard sx={{ p: 3 }}>
      <Stack spacing={2.5}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1}>
          <Stack spacing={0.25}>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Data retention &amp; backup export
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Set how long recordings, chat logs, and audit entries are retained (0 = keep forever),
              or download a full JSON snapshot of your organisation.
            </Typography>
          </Stack>
          <Button
            size="small"
            variant="outlined"
            startIcon={<DownloadOutlinedIcon fontSize="small" />}
            disabled={exporting}
            onClick={handleExport}
          >
            {exporting ? "Exporting…" : "Export data (JSON)"}
          </Button>
        </Stack>

        {query.isLoading ? (
          <Stack sx={{ py: 2, alignItems: "center" }}>
            <CircularProgress size={22} />
          </Stack>
        ) : (
          <Box
            component="form"
            onSubmit={(e) => {
              e.preventDefault();
              saveMutation.mutate();
            }}
          >
            <Stack direction={{ xs: "column", sm: "row" }} spacing={2} alignItems={{ sm: "flex-start" }}>
              <TextField
                label="Live recordings (days)"
                type="number"
                size="small"
                fullWidth
                inputProps={{ min: 0, max: 3650 }}
                value={recordingsDays}
                onChange={(e) => setRecordingsDays(e.target.value)}
                disabled={saveMutation.isPending}
              />
              <TextField
                label="Chat messages (days)"
                type="number"
                size="small"
                fullWidth
                inputProps={{ min: 0, max: 3650 }}
                value={chatDays}
                onChange={(e) => setChatDays(e.target.value)}
                disabled={saveMutation.isPending}
              />
              <TextField
                label="Audit log (days)"
                type="number"
                size="small"
                fullWidth
                inputProps={{ min: 0, max: 3650 }}
                value={auditDays}
                onChange={(e) => setAuditDays(e.target.value)}
                disabled={saveMutation.isPending}
              />
              <Button
                type="submit"
                variant="contained"
                disabled={saveMutation.isPending}
                sx={{ flexShrink: 0, mt: { sm: 0.25 } }}
              >
                {saveMutation.isPending ? "Saving…" : "Save policy"}
              </Button>
            </Stack>
          </Box>
        )}
      </Stack>
    </GlassCard>
  );
}
