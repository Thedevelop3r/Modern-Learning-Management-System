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
import Chip from "@mui/material/Chip";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { createTemplate, deleteTemplate, listTemplates } from "@/lib/api/certificates";
import { ApiError } from "@/lib/api/http";
import type { CertificateTemplate, DocumentKind } from "@/lib/api/types";

const DOCUMENT_KINDS: { value: DocumentKind; label: string }[] = [
  { value: "certificate", label: "Certificate" },
  { value: "id_card", label: "ID card" },
  { value: "offer_letter", label: "Offer letter" },
];

export default function OrganizationCertificatesPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ title: "", body: "", kind: "certificate" as DocumentKind });

  const templatesQuery = useQuery({
    queryKey: ["certificate-templates", accessToken],
    queryFn: () => listTemplates(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () => createTemplate(clientApiOrigin(), accessToken as string, form),
    onSuccess: (template) => {
      showToast(`${template.title} created.`, "success");
      setDialogOpen(false);
      setForm({ title: "", body: "", kind: "certificate" });
      queryClient.invalidateQueries({ queryKey: ["certificate-templates"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not create this template.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteTemplate(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Template deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["certificate-templates"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this template.", "error");
    },
  });

  const columns: DataTableColumn<CertificateTemplate>[] = [
    { key: "title", header: "Title", render: (t) => t.title },
    { key: "kind", header: "Kind", render: (t) => <Chip size="small" label={t.kind} variant="outlined" /> },
    { key: "body", header: "Body", render: (t) => t.body.slice(0, 80) + (t.body.length > 80 ? "…" : "") },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (t) => (
        <IconButton
          size="small"
          aria-label="Delete template"
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(t.id)}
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
            Certificates &amp; ID cards
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Reusable document templates. Issue one to a student from the Students list.
            <code>{"{name}"}</code>, <code>{"{date}"}</code> and <code>{"{organization}"}</code> are
            substituted at issue time.
          </Typography>
        </Stack>
        <Button variant="contained" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add template
        </Button>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={templatesQuery.data}
          rowKey={(t) => t.id}
          isLoading={templatesQuery.isPending}
          error={templatesQuery.error as Error | null}
          onRetry={() => templatesQuery.refetch()}
          emptyMessage="No templates yet."
        />
      </GlassCard>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="sm">
        <DialogTitle>Add template</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Title"
              value={form.title}
              onChange={(e) => setForm((f) => ({ ...f, title: e.target.value }))}
              helperText="Supports {name}, {date}, {organization}."
              fullWidth
              size="small"
            />
            <TextField
              select
              label="Kind"
              size="small"
              value={form.kind}
              onChange={(e) => setForm((f) => ({ ...f, kind: e.target.value as DocumentKind }))}
              helperText="Locked once created."
            >
              {DOCUMENT_KINDS.map((k) => (
                <MenuItem key={k.value} value={k.value}>
                  {k.label}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              label="Body"
              value={form.body}
              onChange={(e) => setForm((f) => ({ ...f, body: e.target.value }))}
              multiline
              minRows={4}
              fullWidth
              size="small"
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.title || !form.body || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
