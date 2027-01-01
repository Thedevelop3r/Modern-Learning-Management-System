"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import PersonAddOutlinedIcon from "@mui/icons-material/PersonAddOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { usePlatformAuth } from "@/lib/auth/PlatformAuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { platformApiOrigin } from "@/lib/platformApi";
import {
  invitePlatformStaff,
  listPlatformStaff,
  setPlatformStaffStatus,
  type CreatedPlatformStaff,
  type PlatformStaffRole,
  type PlatformStaffSummary,
} from "@/lib/api/platformStaff";
import { ApiError } from "@/lib/api/http";

export default function ProvisionerSettingsPage() {
  const { accessToken, me } = usePlatformAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [inviteOpen, setInviteOpen] = useState(false);
  const [form, setForm] = useState<{ email: string; displayName: string; role: PlatformStaffRole }>({
    email: "",
    displayName: "",
    role: "support",
  });
  const [createdStaff, setCreatedStaff] = useState<CreatedPlatformStaff | null>(null);

  const staffQuery = useQuery({
    queryKey: ["platform-staff", accessToken],
    queryFn: () => listPlatformStaff(platformApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const inviteMutation = useMutation({
    mutationFn: () =>
      invitePlatformStaff(platformApiOrigin(), accessToken as string, {
        email: form.email,
        display_name: form.displayName,
        role: form.role,
      }),
    onSuccess: (created) => {
      setCreatedStaff(created);
      setForm({ email: "", displayName: "", role: "support" });
      setInviteOpen(false);
      showToast(`Invited ${created.display_name}.`, "success");
      queryClient.invalidateQueries({ queryKey: ["platform-staff"] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not invite this platform staff account.",
        "error",
      );
    },
  });

  const statusMutation = useMutation({
    mutationFn: ({ id, status }: { id: string; status: "active" | "suspended" }) =>
      setPlatformStaffStatus(platformApiOrigin(), accessToken as string, id, status),
    onSuccess: (_, vars) => {
      showToast(
        vars.status === "suspended" ? "Account suspended." : "Account reactivated.",
        "success",
      );
      queryClient.invalidateQueries({ queryKey: ["platform-staff"] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not update account status.",
        "error",
      );
    },
  });

  const columns: DataTableColumn<PlatformStaffSummary>[] = [
    {
      key: "name",
      header: "Staff member",
      render: (s) => (
        <Stack>
          <Typography variant="body2" sx={{ fontWeight: 600 }}>
            {s.display_name}
          </Typography>
          <Typography variant="caption" color="text.secondary">
            {s.email}
          </Typography>
        </Stack>
      ),
    },
    {
      key: "role",
      header: "Role",
      render: (s) => <Chip size="small" label={s.role} variant="outlined" />,
    },
    {
      key: "status",
      header: "Status",
      render: (s) => <StatusChip status={s.status} />,
    },
    {
      key: "created",
      header: "Created",
      render: (s) => s.created_at.slice(0, 10),
    },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (s) => {
        const isSelf = me?.id === s.id;
        return s.status === "active" ? (
          <Button
            size="small"
            color="error"
            disabled={isSelf || statusMutation.isPending}
            onClick={() => statusMutation.mutate({ id: s.id, status: "suspended" })}
          >
            {isSelf ? "Current user" : "Suspend"}
          </Button>
        ) : (
          <Button
            size="small"
            disabled={statusMutation.isPending}
            onClick={() => statusMutation.mutate({ id: s.id, status: "active" })}
          >
            Reactivate
          </Button>
        );
      },
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Platform settings
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Manage platform administrators and support staff accounts.
          </Typography>
        </Stack>
        <Button
          variant="contained"
          startIcon={<PersonAddOutlinedIcon />}
          onClick={() => setInviteOpen(true)}
        >
          Invite staff
        </Button>
      </Stack>

      {createdStaff ? (
        <Alert severity="success" onClose={() => setCreatedStaff(null)}>
          <strong>{createdStaff.display_name}</strong> ({createdStaff.email}) was created. Temporary
          password (shown once): <code>{createdStaff.temporary_password}</code>
        </Alert>
      ) : null}

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Platform staff accounts
        </Typography>
        <DataTable
          columns={columns}
          rows={staffQuery.data}
          rowKey={(s) => s.id}
          isLoading={staffQuery.isPending}
          error={staffQuery.error as Error | null}
          onRetry={() => staffQuery.refetch()}
          emptyMessage="No platform staff accounts found."
        />
      </GlassCard>

      <Dialog open={inviteOpen} onClose={() => setInviteOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Invite platform staff</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Full name"
              size="small"
              fullWidth
              value={form.displayName}
              onChange={(e) => setForm((f) => ({ ...f, displayName: e.target.value }))}
            />
            <TextField
              label="Email"
              type="email"
              size="small"
              fullWidth
              value={form.email}
              onChange={(e) => setForm((f) => ({ ...f, email: e.target.value }))}
            />
            <TextField
              select
              label="Role"
              size="small"
              value={form.role}
              onChange={(e) => setForm((f) => ({ ...f, role: e.target.value as PlatformStaffRole }))}
            >
              <MenuItem value="support">Support</MenuItem>
              <MenuItem value="admin">Admin</MenuItem>
            </TextField>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setInviteOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.email.trim() || !form.displayName.trim() || inviteMutation.isPending}
            onClick={() => inviteMutation.mutate()}
          >
            Invite
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
