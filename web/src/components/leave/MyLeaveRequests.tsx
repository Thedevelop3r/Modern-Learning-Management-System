"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createLeaveRequest, myLeaveRequests } from "@/lib/api/leaveRequests";
import { ApiError } from "@/lib/api/http";
import type { LeaveRequest } from "@/lib/api/types";

const columns: DataTableColumn<LeaveRequest>[] = [
  { key: "dates", header: "Dates", render: (r) => `${r.starts_on} – ${r.ends_on}` },
  { key: "reason", header: "Reason", render: (r) => r.reason },
  { key: "state", header: "Status", render: (r) => <StatusChip status={r.state} /> },
  { key: "note", header: "Review note", render: (r) => r.review_note ?? "—" },
];

export default function MyLeaveRequests() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ startsOn: "", endsOn: "", reason: "" });

  const requestsQuery = useQuery({
    queryKey: ["my-leave-requests", accessToken],
    queryFn: () => myLeaveRequests(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createLeaveRequest(clientApiOrigin(), accessToken as string, {
        starts_on: form.startsOn,
        ends_on: form.endsOn,
        reason: form.reason,
      }),
    onSuccess: () => {
      showToast("Leave request submitted.", "success");
      setDialogOpen(false);
      setForm({ startsOn: "", endsOn: "", reason: "" });
      queryClient.invalidateQueries({ queryKey: ["my-leave-requests"] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not submit this leave request.",
        "error",
      );
    },
  });

  return (
    <Stack spacing={3}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Leave requests
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Your own requests, newest first.
          </Typography>
        </Stack>
        <Button variant="contained" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Request leave
        </Button>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={requestsQuery.data}
          rowKey={(r) => r.id}
          isLoading={requestsQuery.isPending}
          error={requestsQuery.error as Error | null}
          onRetry={() => requestsQuery.refetch()}
          emptyMessage="No leave requests yet."
        />
      </GlassCard>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Request leave</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Starts on"
              type="date"
              value={form.startsOn}
              onChange={(e) => setForm((f) => ({ ...f, startsOn: e.target.value }))}
              InputLabelProps={{ shrink: true }}
              fullWidth
              size="small"
            />
            <TextField
              label="Ends on"
              type="date"
              value={form.endsOn}
              onChange={(e) => setForm((f) => ({ ...f, endsOn: e.target.value }))}
              InputLabelProps={{ shrink: true }}
              fullWidth
              size="small"
            />
            <TextField
              label="Reason"
              value={form.reason}
              onChange={(e) => setForm((f) => ({ ...f, reason: e.target.value }))}
              multiline
              minRows={2}
              fullWidth
              size="small"
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.startsOn || !form.endsOn || !form.reason || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Submit
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
