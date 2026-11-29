"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import IconButton from "@mui/material/IconButton";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createDefinition, deleteDefinition, listDefinitions } from "@/lib/api/customFields";
import { ApiError } from "@/lib/api/http";
import type { CustomFieldDefinition } from "@/lib/api/types";

const FIELD_TYPES = ["text", "number", "date", "select"];

function DefinitionsSection({ appliesTo }: { appliesTo: "staff" | "student" }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ label: "", fieldType: "text", options: "" });

  const definitionsQuery = useQuery({
    queryKey: ["custom-field-definitions", appliesTo, accessToken],
    queryFn: () => listDefinitions(clientApiOrigin(), accessToken as string, appliesTo),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createDefinition(clientApiOrigin(), accessToken as string, {
        applies_to: appliesTo,
        label: form.label,
        field_type: form.fieldType,
        options:
          form.fieldType === "select"
            ? form.options.split(",").map((o) => o.trim()).filter(Boolean)
            : undefined,
      }),
    onSuccess: () => {
      showToast("Field added.", "success");
      setDialogOpen(false);
      setForm({ label: "", fieldType: "text", options: "" });
      queryClient.invalidateQueries({ queryKey: ["custom-field-definitions", appliesTo] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this field.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteDefinition(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Field deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["custom-field-definitions", appliesTo] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this field.", "error");
    },
  });

  const columns: DataTableColumn<CustomFieldDefinition>[] = [
    { key: "label", header: "Label", render: (d) => d.label },
    { key: "type", header: "Type", render: (d) => d.field_type },
    { key: "options", header: "Options", render: (d) => d.options?.join(", ") ?? "—" },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (d) => (
        <IconButton
          size="small"
          aria-label="Delete field"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(d.id)}
        >
          <DeleteOutlineIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          {appliesTo === "staff" ? "Staff fields" : "Student fields"}
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>

      <DataTable
        columns={columns}
        rows={definitionsQuery.data}
        rowKey={(d) => d.id}
        isLoading={definitionsQuery.isPending}
        error={definitionsQuery.error as Error | null}
        onRetry={() => definitionsQuery.refetch()}
        emptyMessage="No custom fields yet."
      />

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add {appliesTo} field</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Label"
              size="small"
              fullWidth
              value={form.label}
              onChange={(e) => setForm((f) => ({ ...f, label: e.target.value }))}
            />
            <TextField
              select
              label="Type"
              size="small"
              fullWidth
              value={form.fieldType}
              onChange={(e) => setForm((f) => ({ ...f, fieldType: e.target.value }))}
            >
              {FIELD_TYPES.map((type) => (
                <MenuItem key={type} value={type}>
                  {type}
                </MenuItem>
              ))}
            </TextField>
            {form.fieldType === "select" ? (
              <TextField
                label="Options"
                size="small"
                fullWidth
                value={form.options}
                onChange={(e) => setForm((f) => ({ ...f, options: e.target.value }))}
                helperText="Comma-separated, at least two."
              />
            ) : null}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.label || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}

export default function OrganizationCustomFieldsPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Custom fields
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Extra fields to track on staff and student profiles. Edit each person&apos;s own
          values from the &quot;Custom fields&quot; action on their row in Staff or Students.
        </Typography>
      </Stack>

      <DefinitionsSection appliesTo="staff" />
      <DefinitionsSection appliesTo="student" />
    </Stack>
  );
}
