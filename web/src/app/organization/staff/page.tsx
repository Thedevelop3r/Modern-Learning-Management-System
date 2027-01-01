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
import IconButton from "@mui/material/IconButton";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import TuneOutlinedIcon from "@mui/icons-material/TuneOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import CustomFieldsDialog from "@/components/people/CustomFieldsDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createStaff, exportStaffCsv, listStaff } from "@/lib/api/staff";
import { ApiError } from "@/lib/api/http";
import { triggerBlobDownload } from "@/lib/download";
import type { StaffMember } from "@/lib/api/types";

export default function OrganizationStaffPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ firstName: "", lastName: "", email: "", jobTitle: "" });
  const [customFieldsFor, setCustomFieldsFor] = useState<StaffMember | null>(null);
  const [statusFilter, setStatusFilter] = useState<string>("");
  const [exporting, setExporting] = useState(false);

  const columns: DataTableColumn<StaffMember>[] = [
    { key: "staff_id", header: "Staff ID", render: (s) => s.staff_id },
    { key: "name", header: "Name", render: (s) => s.display_name },
    { key: "job_title", header: "Job title", render: (s) => s.job_title ?? "—" },
    { key: "email", header: "Email", render: (s) => s.email },
    { key: "status", header: "Status", render: (s) => <StatusChip status={s.status} /> },
    {
      key: "custom_fields",
      header: "",
      align: "right",
      render: (s) => (
        <IconButton size="small" aria-label="Custom fields" onClick={() => setCustomFieldsFor(s)}>
          <TuneOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  const staffQuery = useQuery({
    queryKey: ["staff", accessToken, statusFilter],
    queryFn: () =>
      listStaff(clientApiOrigin(), accessToken as string, {
        status: statusFilter || undefined,
      }),
    enabled: !!accessToken,
  });

  async function handleExportCsv() {
    if (!accessToken) return;
    setExporting(true);
    try {
      const blob = await exportStaffCsv(clientApiOrigin(), accessToken, {
        status: statusFilter || undefined,
      });
      triggerBlobDownload(blob, "staff.csv");
    } catch (error) {
      showToast(
        error instanceof ApiError ? error.message : "Could not export staff CSV.",
        "error",
      );
    } finally {
      setExporting(false);
    }
  }

  const createMutation = useMutation({
    mutationFn: () =>
      createStaff(clientApiOrigin(), accessToken as string, {
        first_name: form.firstName,
        last_name: form.lastName,
        email: form.email || undefined,
        job_title: form.jobTitle || undefined,
      }),
    onSuccess: (created) => {
      showToast(`${created.staff.display_name} added — temporary password shown once.`, "success");
      setDialogOpen(false);
      setForm({ firstName: "", lastName: "", email: "", jobTitle: "" });
      queryClient.invalidateQueries({ queryKey: ["staff"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add staff.", "error");
    },
  });

  return (
    <Stack spacing={3}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" spacing={2} flexWrap="wrap" useFlexGap>
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Staff directory
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Everyone with a staff account at this organization.
          </Typography>
        </Stack>
        <Stack direction="row" spacing={1.5} alignItems="center">
          <TextField
            select
            size="small"
            label="Status"
            value={statusFilter}
            onChange={(e) => setStatusFilter(e.target.value)}
            sx={{ minWidth: 140 }}
          >
            <MenuItem value="">All statuses</MenuItem>
            <MenuItem value="active">Active</MenuItem>
            <MenuItem value="suspended">Suspended</MenuItem>
          </TextField>
          <Button
            variant="outlined"
            startIcon={<DownloadOutlinedIcon />}
            disabled={exporting || !accessToken}
            onClick={handleExportCsv}
          >
            {exporting ? "Exporting…" : "Export CSV"}
          </Button>
          <Button variant="contained" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
            Add staff
          </Button>
        </Stack>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={staffQuery.data}
          rowKey={(s) => s.user_id}
          isLoading={staffQuery.isPending}
          error={staffQuery.error as Error | null}
          onRetry={() => staffQuery.refetch()}
          emptyMessage="No staff yet — add the first one above."
        />
      </GlassCard>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add staff</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="First name"
              value={form.firstName}
              onChange={(e) => setForm((f) => ({ ...f, firstName: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Last name"
              value={form.lastName}
              onChange={(e) => setForm((f) => ({ ...f, lastName: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Job title"
              value={form.jobTitle}
              onChange={(e) => setForm((f) => ({ ...f, jobTitle: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Email"
              type="email"
              value={form.email}
              onChange={(e) => setForm((f) => ({ ...f, email: e.target.value }))}
              helperText="Leave blank if the staff account template generates one."
              fullWidth
              size="small"
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.firstName || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>

      {customFieldsFor ? (
        <CustomFieldsDialog
          subjectType="staff"
          userId={customFieldsFor.user_id}
          displayName={customFieldsFor.display_name}
          onClose={() => setCustomFieldsFor(null)}
        />
      ) : null}
    </Stack>
  );
}
