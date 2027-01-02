"use client";

import { useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import RefreshOutlinedIcon from "@mui/icons-material/RefreshOutlined";
import SendOutlinedIcon from "@mui/icons-material/SendOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { getSystemHealth, sendTestEmail } from "@/lib/api/system";
import { useToast } from "@/lib/toast/ToastContext";

export default function SystemHealthSection() {
  const { accessToken, me } = useAuth();
  const { showToast } = useToast();
  const [recipient, setRecipient] = useState(me?.email ?? "");

  const query = useQuery({
    queryKey: ["system-health", accessToken],
    queryFn: () => getSystemHealth(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const testEmailMutation = useMutation({
    mutationFn: () => sendTestEmail(clientApiOrigin(), accessToken as string, recipient.trim()),
    onSuccess: (res) => {
      showToast(`Test email sent to ${res.sent_to}.`, "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not send test email.", "error");
    },
  });

  const health = query.data;

  return (
    <GlassCard sx={{ p: 3 }}>
      <Stack spacing={2.5}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1}>
          <Stack spacing={0.25}>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              System health &amp; storage
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Runtime status for database, object storage, event bus, and outgoing SMTP email.
            </Typography>
          </Stack>
          <Button
            size="small"
            variant="outlined"
            startIcon={<RefreshOutlinedIcon fontSize="small" />}
            disabled={query.isFetching}
            onClick={() => query.refetch()}
          >
            Refresh
          </Button>
        </Stack>

        {query.isLoading ? (
          <Stack sx={{ py: 2, alignItems: "center" }}>
            <CircularProgress size={22} />
          </Stack>
        ) : health ? (
          <>
            <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
              <Chip size="small" label={`v${health.version}`} variant="outlined" />
              <Chip
                size="small"
                color="primary"
                label={health.deployment_mode === "standalone" ? "Standalone" : "Multi-tenant"}
              />
              <Chip
                size="small"
                color={health.database_ok ? "success" : "error"}
                label={health.database_ok ? "PostgreSQL: OK" : "PostgreSQL: Error"}
              />
              <Chip
                size="small"
                color={health.storage_ok ? "success" : "warning"}
                label={health.storage_ok ? "Object Storage: OK" : "Object Storage: Unreachable"}
              />
              <Chip
                size="small"
                color={health.events_connected ? "success" : "default"}
                label={health.events_connected ? "Redis Pub/Sub: Connected" : "Redis Pub/Sub: Local TTL"}
              />
            </Stack>

            <Typography variant="caption" color="text.secondary">
              Bucket: <code>{health.bucket_name}</code> · Users: <strong>{health.users_count}</strong> ·
              Courses: <strong>{health.courses_count}</strong>
            </Typography>
          </>
        ) : null}

        <Box
          component="form"
          onSubmit={(e) => {
            e.preventDefault();
            testEmailMutation.mutate();
          }}
        >
          <Stack direction={{ xs: "column", sm: "row" }} spacing={1.5} alignItems={{ sm: "center" }}>
            <TextField
              label="Test email recipient"
              type="email"
              placeholder="admin@school.edu"
              size="small"
              fullWidth
              value={recipient}
              onChange={(e) => setRecipient(e.target.value)}
              disabled={testEmailMutation.isPending}
            />
            <Button
              type="submit"
              variant="outlined"
              startIcon={<SendOutlinedIcon fontSize="small" />}
              disabled={testEmailMutation.isPending || !recipient.trim()}
              sx={{ flexShrink: 0 }}
            >
              {testEmailMutation.isPending ? "Sending…" : "Send test email"}
            </Button>
          </Stack>
        </Box>
      </Stack>
    </GlassCard>
  );
}
