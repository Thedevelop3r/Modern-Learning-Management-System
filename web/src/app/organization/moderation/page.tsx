"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import ToggleButton from "@mui/material/ToggleButton";
import ToggleButtonGroup from "@mui/material/ToggleButtonGroup";
import CircularProgress from "@mui/material/CircularProgress";
import GlassCard from "@/components/ui/GlassCard";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { listMessageReports, resolveMessageReport } from "@/lib/api/chat";
import { ApiError } from "@/lib/api/http";
import type { MessageReport, MessageReportStatus } from "@/lib/api/types";

function ReportCard({ report }: { report: MessageReport }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const resolveMutation = useMutation({
    mutationFn: (action: "dismiss" | "delete_message") =>
      resolveMessageReport(clientApiOrigin(), accessToken as string, report.id, { action }),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["message-reports"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not resolve this report.", "error");
    },
  });

  return (
    <GlassCard sx={{ p: 2 }}>
      <Stack spacing={1}>
        <Stack direction="row" justifyContent="space-between" alignItems="flex-start">
          <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
            Reported by {report.reporter_display_name}
          </Typography>
          <StatusChip status={report.status === "open" ? "pending" : "resolved"} />
        </Stack>
        <Typography variant="caption" color="text.secondary">
          From {report.sender_display_name} · {new Date(report.created_at).toLocaleString()}
        </Typography>
        <Typography variant="body2" sx={{ fontStyle: "italic" }}>
          &quot;{report.message_body}&quot;
        </Typography>
        <Typography variant="body2">
          <strong>Reason:</strong> {report.reason}
        </Typography>
        {report.status === "resolved" ? (
          <Typography variant="caption" color="text.secondary">
            Resolved: {report.action_taken === "message_deleted" ? "message deleted" : "dismissed"}
          </Typography>
        ) : (
          <Stack direction="row" spacing={1}>
            <Button size="small" disabled={resolveMutation.isPending} onClick={() => resolveMutation.mutate("dismiss")}>
              Dismiss
            </Button>
            <Button
              size="small"
              color="error"
              disabled={resolveMutation.isPending}
              onClick={() => resolveMutation.mutate("delete_message")}
            >
              Delete message
            </Button>
          </Stack>
        )}
      </Stack>
    </GlassCard>
  );
}

export default function ModerationPage() {
  const { accessToken } = useAuth();
  const [status, setStatus] = useState<MessageReportStatus | "all">("open");

  const reportsQuery = useQuery({
    queryKey: ["message-reports", status, accessToken],
    queryFn: () =>
      listMessageReports(clientApiOrigin(), accessToken as string, status === "all" ? undefined : status),
    enabled: !!accessToken,
  });

  const reports = reportsQuery.data ?? [];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Chat moderation
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Messages reported by anyone in the organization, for review. Requires the{" "}
          <code>chat.moderate</code> permission.
        </Typography>
      </Stack>

      <ToggleButtonGroup
        value={status}
        exclusive
        size="small"
        onChange={(_, value) => value && setStatus(value)}
      >
        <ToggleButton value="open">Open</ToggleButton>
        <ToggleButton value="resolved">Resolved</ToggleButton>
        <ToggleButton value="all">All</ToggleButton>
      </ToggleButtonGroup>

      {reportsQuery.isPending ? (
        <Stack sx={{ py: 4, alignItems: "center" }}>
          <CircularProgress size={28} />
        </Stack>
      ) : reportsQuery.error ? (
        <Stack sx={{ py: 4, alignItems: "center", gap: 1.5 }}>
          <Typography variant="body2" color="error">
            {(reportsQuery.error as Error).message}
          </Typography>
          <Button size="small" onClick={() => reportsQuery.refetch()}>
            Try again
          </Button>
        </Stack>
      ) : reports.length === 0 ? (
        <Typography variant="body2" color="text.secondary">
          No reports here.
        </Typography>
      ) : (
        <Stack spacing={1.5}>
          {reports.map((report) => (
            <ReportCard key={report.id} report={report} />
          ))}
        </Stack>
      )}
    </Stack>
  );
}
