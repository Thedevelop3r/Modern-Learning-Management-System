"use client";

import { useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import FormControlLabel from "@mui/material/FormControlLabel";
import IconButton from "@mui/material/IconButton";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Tooltip from "@mui/material/Tooltip";
import Typography from "@mui/material/Typography";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import EditOutlinedIcon from "@mui/icons-material/EditOutlined";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  createRole,
  deleteRole,
  listPermissions,
  listRoles,
  updateRole,
  type PermissionInfo,
  type RoleInfo,
} from "@/lib/api/roles";
import { useToast } from "@/lib/toast/ToastContext";

export default function RolesSettingsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<RoleInfo | null>(null);
  const [name, setName] = useState("");
  const [selectedPermissions, setSelectedPermissions] = useState<string[]>([]);

  const rolesQuery = useQuery({
    queryKey: ["org-roles", accessToken],
    queryFn: () => listRoles(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const permissionsQuery = useQuery({
    queryKey: ["org-permissions", accessToken],
    queryFn: () => listPermissions(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const groupedPermissions = useMemo(() => {
    const groups = new Map<string, PermissionInfo[]>();
    for (const perm of permissionsQuery.data ?? []) {
      const list = groups.get(perm.group) ?? [];
      list.push(perm);
      groups.set(perm.group, list);
    }
    return Array.from(groups.entries());
  }, [permissionsQuery.data]);

  const saveMutation = useMutation({
    mutationFn: () =>
      editing
        ? updateRole(clientApiOrigin(), accessToken as string, editing.key, {
            name: name.trim(),
            permissions: selectedPermissions,
          })
        : createRole(clientApiOrigin(), accessToken as string, {
            name: name.trim(),
            permissions: selectedPermissions,
          }),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["org-roles"] });
      setDialogOpen(false);
      setEditing(null);
      showToast(editing ? "Role updated." : "Custom role created.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not save role.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (key: string) => deleteRole(clientApiOrigin(), accessToken as string, key),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["org-roles"] });
      showToast("Custom role deleted.", "success");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not delete role.", "error");
    },
  });

  function openCreate() {
    setEditing(null);
    setName("");
    setSelectedPermissions([]);
    setDialogOpen(true);
  }

  function openEdit(role: RoleInfo) {
    setEditing(role);
    setName(role.name);
    setSelectedPermissions([...role.permissions]);
    setDialogOpen(true);
  }

  function togglePerm(key: string) {
    setSelectedPermissions((prev) =>
      prev.includes(key) ? prev.filter((item) => item !== key) : [...prev, key],
    );
  }

  return (
    <GlassCard sx={{ p: 3 }}>
      <Stack spacing={2}>
        <Stack direction="row" justifyContent="space-between" alignItems="center" flexWrap="wrap" gap={1}>
          <Stack spacing={0.25}>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              Roles &amp; permissions
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Inspect built-in roles and create custom roles with fine-grained permissions.
            </Typography>
          </Stack>
          <Button
            variant="contained"
            size="small"
            startIcon={<AddOutlinedIcon />}
            onClick={openCreate}
          >
            New custom role
          </Button>
        </Stack>

        {rolesQuery.isLoading ? (
          <Stack sx={{ py: 3, alignItems: "center" }}>
            <CircularProgress size={24} />
          </Stack>
        ) : (
          <Stack spacing={1.5}>
            {rolesQuery.data?.map((role) => (
              <Box
                key={role.key}
                sx={{ p: 2, borderRadius: 2, border: "1px solid", borderColor: "divider" }}
              >
                <Stack
                  direction={{ xs: "column", sm: "row" }}
                  justifyContent="space-between"
                  alignItems={{ xs: "flex-start", sm: "center" }}
                  spacing={1}
                >
                  <Stack spacing={0.75}>
                    <Stack direction="row" spacing={1} alignItems="center">
                      <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                        {role.name}
                      </Typography>
                      <Chip
                        size="small"
                        label={role.system ? "System" : "Custom"}
                        variant={role.system ? "outlined" : "filled"}
                      />
                      <Typography variant="caption" color="text.secondary">
                        {role.permissions.length} permissions
                      </Typography>
                    </Stack>
                    <Stack direction="row" spacing={0.5} flexWrap="wrap" useFlexGap>
                      {role.permissions.slice(0, 8).map((p) => (
                        <Chip key={p} size="small" label={p} variant="outlined" />
                      ))}
                      {role.permissions.length > 8 ? (
                        <Chip
                          size="small"
                          label={`+${role.permissions.length - 8} more`}
                          variant="outlined"
                        />
                      ) : null}
                    </Stack>
                  </Stack>

                  {!role.system ? (
                    <Stack direction="row" spacing={0.5}>
                      <Tooltip title="Edit role">
                        <IconButton
                          size="small"
                          aria-label={`Edit ${role.name}`}
                          onClick={() => openEdit(role)}
                        >
                          <EditOutlinedIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                      <Tooltip title="Delete role">
                        <IconButton
                          size="small"
                          color="error"
                          aria-label={`Delete ${role.name}`}
                          disabled={deleteMutation.isPending}
                          onClick={() => deleteMutation.mutate(role.key)}
                        >
                          <DeleteOutlineOutlinedIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                    </Stack>
                  ) : null}
                </Stack>
              </Box>
            ))}
          </Stack>
        )}
      </Stack>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} maxWidth="md" fullWidth>
        <DialogTitle>{editing ? `Edit ${editing.name}` : "Create custom role"}</DialogTitle>
        <DialogContent>
          <Stack spacing={2.5} sx={{ mt: 1 }}>
            <TextField
              label="Role name"
              placeholder="Exam coordinator"
              size="small"
              fullWidth
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
            {groupedPermissions.map(([group, perms]) => (
              <Box key={group}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 0.5, textTransform: "capitalize" }}>
                  {group}
                </Typography>
                <Stack spacing={0.25}>
                  {perms.map((perm) => (
                    <FormControlLabel
                      key={perm.key}
                      control={
                        <Checkbox
                          size="small"
                          checked={selectedPermissions.includes(perm.key)}
                          onChange={() => togglePerm(perm.key)}
                        />
                      }
                      label={
                        <Typography variant="body2">
                          <strong>{perm.key}</strong> — {perm.description}
                        </Typography>
                      }
                    />
                  ))}
                </Stack>
              </Box>
            ))}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={saveMutation.isPending || !name.trim() || selectedPermissions.length === 0}
            onClick={() => saveMutation.mutate()}
          >
            {saveMutation.isPending ? "Saving…" : editing ? "Save changes" : "Create role"}
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}
