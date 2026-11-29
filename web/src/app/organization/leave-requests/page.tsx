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
import MenuItem from "@mui/material/MenuItem";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { approveLeaveRequest, listLeaveRequests, rejectLeaveRequest } from "@/lib/api/leaveRequests";
import { ApiError } from "@/lib/api/http";
import type { LeaveRequest, LeaveRequestState } from "@/lib/api/types";

function RejectDialog({ request, onClose }: { request: LeaveRequest; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [note, setNote] = useState("");

  const rejectMutation = useMutation({
    mutationFn: () => rejectLeaveRequest(clientApiOrigin(), accessToken as string, request.id, { note }),
    onSuccess: () => {
      showToast("Request rejected.", "success");
      queryClient.invalidateQueries({ queryKey: ["leave-requests"] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not reject this request.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Reject leave request</DialogTitle>
      <DialogContent>
        <TextField
          label="Note"
          value={note}
          onChange={(e) => setNote(e.target.value)}
          multiline
          minRows={2}
          fullWidth
          size="small"
          sx={{ mt: 1 }}
          helperText="Shown to the requester."
        />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          color="error"
          disabled={!note || rejectMutation.isPending}
          onClick={() => rejectMutation.mutate()}
        >
          Reject
        </Button>
      </DialogActions>
    </Dialog>
  );
}

export default function OrganizationLeaveRequestsPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [stateFilter, setStateFilter] = useState<LeaveRequestState | "">("pending");
  const [rejecting, setRejecting] = useState<LeaveRequest | null>(null);

  const requestsQuery = useQuery({
    queryKey: ["leave-requests", accessToken, stateFilter],
    queryFn: () => listLeaveRequests(clientApiOrigin(), accessToken as string, stateFilter || undefined),
    enabled: !!accessToken,
  });

  const approveMutation = useMutation({
    mutationFn: (id: string) => approveLeaveRequest(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Request approved.", "success");
      queryClient.invalidateQueries({ queryKey: ["leave-requests"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not approve this request.", "error");
    },
  });

  const columns: DataTableColumn<LeaveRequest>[] = [
    { key: "requester", header: "Requester", render: (r) => r.requester_name },
    { key: "dates", header: "Dates", render: (r) => `${r.starts_on} – ${r.ends_on}` },
    { key: "reason", header: "Reason", render: (r) => r.reason },
    { key: "state", header: "Status", render: (r) => <StatusChip status={r.state} /> },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (r) =>
        r.state === "pending" ? (
          <Stack direction="row" spacing={0.5} justifyContent="flex-end">
            <Button
              size="small"
              disabled={approveMutation.isPending}
              onClick={() => approveMutation.mutate(r.id)}
            >
              Approve
            </Button>
            <Button size="small" color="error" onClick={() => setRejecting(r)}>
              Reject
            </Button>
          </Stack>
        ) : null,
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Leave requests
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Everything you hold review permission over.
          </Typography>
        </Stack>
        <TextField
          select
          size="small"
          value={stateFilter}
          onChange={(e) => setStateFilter(e.target.value as LeaveRequestState | "")}
          sx={{ width: 160 }}
        >
          <MenuItem value="pending">Pending</MenuItem>
          <MenuItem value="approved">Approved</MenuItem>
          <MenuItem value="rejected">Rejected</MenuItem>
          <MenuItem value="">All</MenuItem>
        </TextField>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={requestsQuery.data}
          rowKey={(r) => r.id}
          isLoading={requestsQuery.isPending}
          error={requestsQuery.error as Error | null}
          onRetry={() => requestsQuery.refetch()}
          emptyMessage="Nothing matches this filter."
        />
      </GlassCard>

      {rejecting ? <RejectDialog request={rejecting} onClose={() => setRejecting(null)} /> : null}
    </Stack>
  );
}
