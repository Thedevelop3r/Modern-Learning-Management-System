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
import { getFeeReminderSettings, updateFeeReminderSettings } from "@/lib/api/finance";
import { ApiError } from "@/lib/api/http";
import { useToast } from "@/lib/toast/ToastContext";

export default function FeeRemindersSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const query = useQuery({
    queryKey: ["fee-reminder-settings", accessToken],
    queryFn: () => getFeeReminderSettings(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const [enabled, setEnabled] = useState(true);
  const [daysBeforeText, setDaysBeforeText] = useState("7, 1");
  const [overdueEvery, setOverdueEvery] = useState("7");

  useEffect(() => {
    if (!query.data) return;
    setEnabled(query.data.enabled);
    setDaysBeforeText(query.data.days_before_due.join(", "));
    setOverdueEvery(String(query.data.remind_overdue_every_days));
  }, [query.data]);

  const saveMutation = useMutation({
    mutationFn: () => {
      const parsedDays = daysBeforeText
        .split(",")
        .map((s) => Number.parseInt(s.trim(), 10))
        .filter((n) => Number.isFinite(n) && n >= 0 && n <= 365);
      const parsedOverdue = Math.max(1, Math.min(90, Number.parseInt(overdueEvery, 10) || 7));
      return updateFeeReminderSettings(clientApiOrigin(), accessToken as string, {
        enabled,
        days_before_due: parsedDays,
        remind_overdue_every_days: parsedOverdue,
      });
    },
    onSuccess: (updated) => {
      queryClient.setQueryData(["fee-reminder-settings", accessToken], updated);
      showToast("Fee reminder schedule updated.", "success");
    },
    onError: (err) => {
      showToast(
        err instanceof ApiError ? err.message : "Could not save fee reminder settings.",
        "error",
      );
    },
  });

  return (
    <GlassCard sx={{ p: 3 }}>
      <Stack spacing={2}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1}>
          <Stack spacing={0.25}>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Automatic fee reminders
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Email students and linked guardians before invoices are due and periodically while
              overdue.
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
            label={enabled ? "Enabled" : "Paused"}
          />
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
                label="Days before due date"
                placeholder="7, 1"
                size="small"
                fullWidth
                value={daysBeforeText}
                onChange={(e) => setDaysBeforeText(e.target.value)}
                disabled={saveMutation.isPending}
                helperText="Comma-separated days before due_on (e.g. 7, 3, 1)"
              />
              <TextField
                label="Overdue repeat interval (days)"
                type="number"
                size="small"
                fullWidth
                inputProps={{ min: 1, max: 90 }}
                value={overdueEvery}
                onChange={(e) => setOverdueEvery(e.target.value)}
                disabled={saveMutation.isPending}
                helperText="Days between overdue reminders (1–90)"
              />
              <Button
                type="submit"
                variant="contained"
                disabled={saveMutation.isPending}
                sx={{ flexShrink: 0, mt: { sm: 0.25 } }}
              >
                {saveMutation.isPending ? "Saving…" : "Save schedule"}
              </Button>
            </Stack>
          </Box>
        )}
      </Stack>
    </GlassCard>
  );
}
