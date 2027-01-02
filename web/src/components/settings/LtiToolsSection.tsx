"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import IconButton from "@mui/material/IconButton";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  createLtiTool,
  deleteLtiTool,
  listLtiTools,
  type LtiTool,
} from "@/lib/api/interoperability";

export default function LtiToolsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [clientId, setClientId] = useState("");
  const [oidcLoginUrl, setOidcLoginUrl] = useState("");
  const [launchUrl, setLaunchUrl] = useState("");
  const [jwksUrl, setJwksUrl] = useState("");

  const toolsQuery = useQuery({
    queryKey: ["lti-tools", accessToken],
    queryFn: () => listLtiTools(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createLtiTool(clientApiOrigin(), accessToken as string, {
        name,
        client_id: clientId,
        oidc_login_url: oidcLoginUrl,
        launch_url: launchUrl,
        jwks_url: jwksUrl || undefined,
      }),
    onSuccess: () => {
      showToast("LTI 1.3 tool registered.", "success");
      setOpen(false);
      setName("");
      setClientId("");
      setOidcLoginUrl("");
      setLaunchUrl("");
      setJwksUrl("");
      queryClient.invalidateQueries({ queryKey: ["lti-tools"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not register LTI tool.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteLtiTool(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("LTI tool deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["lti-tools"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not delete LTI tool.", "error");
    },
  });

  const columns: DataTableColumn<LtiTool>[] = [
    { key: "name", header: "Tool", render: (t) => t.name },
    { key: "client_id", header: "Client ID", render: (t) => t.client_id },
    { key: "deployment_id", header: "Deployment ID", render: (t) => t.deployment_id },
    { key: "launch_url", header: "Launch URL", render: (t) => t.launch_url },
    {
      key: "status",
      header: "Status",
      render: (t) => <StatusChip status={t.enabled ? "active" : "inactive"} />,
    },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (t) => (
        <IconButton
          size="small"
          aria-label={`Delete ${t.name}`}
          disabled={deleteMutation.isPending}
          onClick={() => deleteMutation.mutate(t.id)}
        >
          <DeleteOutlineIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" spacing={2}>
          <Stack>
            <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
              LTI 1.3 external tools
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Register external learning tools (LTI 1.3 Advantage) available for course launches.
            </Typography>
          </Stack>
          <Button
            size="small"
            variant="outlined"
            startIcon={<AddOutlinedIcon />}
            onClick={() => setOpen(true)}
          >
            Add LTI tool
          </Button>
        </Stack>

        <DataTable
          columns={columns}
          rows={toolsQuery.data}
          rowKey={(t) => t.id}
          isLoading={toolsQuery.isPending}
          error={toolsQuery.error as Error | null}
          onRetry={() => toolsQuery.refetch()}
          emptyMessage="No LTI 1.3 tools configured yet."
        />
      </Stack>

      <Dialog open={open} onClose={() => setOpen(false)} maxWidth="sm" fullWidth>
        <DialogTitle>Register LTI 1.3 external tool</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Tool name"
              size="small"
              fullWidth
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
            <TextField
              label="Client ID"
              size="small"
              fullWidth
              value={clientId}
              onChange={(e) => setClientId(e.target.value)}
            />
            <TextField
              label="OIDC Login Initiation URL"
              size="small"
              fullWidth
              placeholder="https://tool.example.edu/lti/login"
              value={oidcLoginUrl}
              onChange={(e) => setOidcLoginUrl(e.target.value)}
            />
            <TextField
              label="Target Launch URL"
              size="small"
              fullWidth
              placeholder="https://tool.example.edu/lti/launch"
              value={launchUrl}
              onChange={(e) => setLaunchUrl(e.target.value)}
            />
            <TextField
              label="Public Keyset (JWKS) URL (optional)"
              size="small"
              fullWidth
              placeholder="https://tool.example.edu/.well-known/jwks.json"
              value={jwksUrl}
              onChange={(e) => setJwksUrl(e.target.value)}
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={
              !name.trim() ||
              !clientId.trim() ||
              !oidcLoginUrl.trim() ||
              !launchUrl.trim() ||
              createMutation.isPending
            }
            onClick={() => createMutation.mutate()}
          >
            Register tool
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}
