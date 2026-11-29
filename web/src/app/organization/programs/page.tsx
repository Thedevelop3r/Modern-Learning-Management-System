"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import IconButton from "@mui/material/IconButton";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createProgram, deleteProgram, listPrograms } from "@/lib/api/programs";
import { ApiError } from "@/lib/api/http";
import type { Program } from "@/lib/api/types";

export default function OrganizationProgramsPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ code: "", name: "" });

  const programsQuery = useQuery({
    queryKey: ["programs", accessToken],
    queryFn: () => listPrograms(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () => createProgram(clientApiOrigin(), accessToken as string, form),
    onSuccess: (program) => {
      showToast(`${program.name} created.`, "success");
      setDialogOpen(false);
      setForm({ code: "", name: "" });
      queryClient.invalidateQueries({ queryKey: ["programs"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not create this program.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteProgram(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Program deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["programs"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this program.", "error");
    },
  });

  const columns: DataTableColumn<Program>[] = [
    { key: "code", header: "Code", render: (p) => p.code },
    { key: "name", header: "Name", render: (p) => p.name },
    { key: "scope", header: "Scope", render: (p) => (p.department_id ? "Department" : "Organisation-wide") },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (p) => (
        <IconButton
          size="small"
          aria-label="Delete program"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(p.id)}
        >
          <DeleteOutlineIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Programs
          </Typography>
          <Typography variant="body2" color="text.secondary">
            What students are admitted to — a degree, a school grade, and so on.
          </Typography>
        </Stack>
        <Button variant="contained" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add program
        </Button>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={programsQuery.data}
          rowKey={(p) => p.id}
          isLoading={programsQuery.isPending}
          error={programsQuery.error as Error | null}
          onRetry={() => programsQuery.refetch()}
          emptyMessage="No programs yet — add the first one above."
        />
      </GlassCard>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add program</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Code"
              placeholder="BSCS"
              value={form.code}
              onChange={(e) => setForm((f) => ({ ...f, code: e.target.value }))}
              helperText="1–16 letters, digits and hyphens."
              fullWidth
              size="small"
            />
            <TextField
              label="Name"
              placeholder="BS Computer Science"
              value={form.name}
              onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
              helperText="Created organisation-wide — assigning it to one department isn't supported by this form yet."
              fullWidth
              size="small"
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.code || !form.name || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
