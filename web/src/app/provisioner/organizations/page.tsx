"use client";

import { useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import InputAdornment from "@mui/material/InputAdornment";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import Divider from "@mui/material/Divider";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import IconButton from "@mui/material/IconButton";
import SearchOutlinedIcon from "@mui/icons-material/SearchOutlined";
import VisibilityOutlinedIcon from "@mui/icons-material/VisibilityOutlined";
import BlockOutlinedIcon from "@mui/icons-material/BlockOutlined";
import PlayArrowOutlinedIcon from "@mui/icons-material/PlayArrowOutlined";
import SwapHorizOutlinedIcon from "@mui/icons-material/SwapHorizOutlined";
import ContentCopyOutlinedIcon from "@mui/icons-material/ContentCopyOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { usePlatformAuth } from "@/lib/auth/PlatformAuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { platformApiOrigin } from "@/lib/platformApi";
import {
  addSupportNote,
  getOrganization,
  getOrganizationUsage,
  impersonateOrganizationUser,
  listOrganizations,
  listSupportNotes,
  reactivateOrganization,
  suspendOrganization,
} from "@/lib/api/platformOrganizations";
import { ApiError } from "@/lib/api/http";
import type {
  ImpersonationToken,
  PlatformOrganizationDetail,
  PlatformOrganizationSummary,
  PlatformOrganizationUsage,
} from "@/lib/api/types";

const STATUS_OPTIONS = ["", "pending_verification", "provisioning", "active", "suspended", "failed"];

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / 1024 ** exponent;
  return `${value.toFixed(value >= 10 || exponent === 0 ? 0 : 1)} ${units[exponent]}`;
}

function SuspendDialog({
  organization,
  onClose,
  onSuspended,
}: {
  organization: PlatformOrganizationSummary | PlatformOrganizationDetail;
  onClose: () => void;
  onSuspended: () => void;
}) {
  const { accessToken } = usePlatformAuth();
  const { showToast } = useToast();
  const [reason, setReason] = useState("");

  const mutation = useMutation({
    mutationFn: () =>
      suspendOrganization(platformApiOrigin(), accessToken as string, organization.id, { reason }),
    onSuccess: () => {
      showToast(`${organization.name} suspended.`, "success");
      onSuspended();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not suspend this organization.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Suspend {organization.name}?</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <Typography variant="body2" color="text.secondary">
            Staff and students at this organization will be signed out and blocked from signing back
            in until it&apos;s reactivated.
          </Typography>
          <TextField
            label="Reason"
            multiline
            minRows={2}
            fullWidth
            size="small"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            helperText="Recorded against the organization for audit purposes."
          />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          color="error"
          variant="contained"
          disabled={!reason.trim() || mutation.isPending}
          onClick={() => mutation.mutate()}
        >
          Suspend
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function SupportNotesSection({ organizationId }: { organizationId: string }) {
  const { accessToken } = usePlatformAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [note, setNote] = useState("");

  const notesQuery = useQuery({
    queryKey: ["platform-organization-support-notes", organizationId, accessToken],
    queryFn: () => listSupportNotes(platformApiOrigin(), accessToken as string, organizationId),
    enabled: !!accessToken,
  });

  const addMutation = useMutation({
    mutationFn: () =>
      addSupportNote(platformApiOrigin(), accessToken as string, organizationId, { note }),
    onSuccess: () => {
      setNote("");
      queryClient.invalidateQueries({
        queryKey: ["platform-organization-support-notes", organizationId],
      });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this note.", "error");
    },
  });

  return (
    <Stack spacing={1.5}>
      <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
        Support notes
      </Typography>
      <Typography variant="caption" color="text.secondary">
        Internal only — never shown to the organization.
      </Typography>

      {notesQuery.isPending ? (
        <Typography variant="body2" color="text.secondary">
          Loading…
        </Typography>
      ) : notesQuery.data && notesQuery.data.length > 0 ? (
        <Stack spacing={1.5}>
          {notesQuery.data.map((n) => (
            <Stack key={n.id} spacing={0.25} sx={{ pb: 1, borderBottom: "1px solid", borderColor: "divider" }}>
              <Typography variant="body2">{n.note}</Typography>
              <Typography variant="caption" color="text.secondary">
                {n.staff_name ?? "Unknown staff"} · {new Date(n.created_at).toLocaleString()}
              </Typography>
            </Stack>
          ))}
        </Stack>
      ) : (
        <Typography variant="body2" color="text.secondary">
          No support notes yet.
        </Typography>
      )}

      <Stack direction="row" spacing={1}>
        <TextField
          size="small"
          fullWidth
          placeholder="Add a note…"
          value={note}
          onChange={(e) => setNote(e.target.value)}
          disabled={addMutation.isPending}
        />
        <Button
          variant="outlined"
          disabled={!note.trim() || addMutation.isPending}
          onClick={() => addMutation.mutate()}
        >
          Add
        </Button>
      </Stack>
    </Stack>
  );
}

function ImpersonateDialog({
  organization,
  onClose,
}: {
  organization: PlatformOrganizationDetail;
  onClose: () => void;
}) {
  const { accessToken } = usePlatformAuth();
  const { showToast } = useToast();
  const [user, setUser] = useState("");
  const [reason, setReason] = useState("");
  const [issued, setIssued] = useState<ImpersonationToken | null>(null);

  const mutation = useMutation({
    mutationFn: () =>
      impersonateOrganizationUser(platformApiOrigin(), accessToken as string, organization.id, {
        user,
        reason,
      }),
    onSuccess: (token) => {
      setIssued(token);
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not issue an impersonation token.",
        "error",
      );
    },
  });

  async function copyToken() {
    if (!issued) return;
    try {
      await navigator.clipboard.writeText(issued.access_token);
      showToast("Access token copied.", "success");
    } catch {
      showToast("Could not copy the token — select and copy it manually.", "error");
    }
  }

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Impersonate a user at {organization.name}</DialogTitle>
      <DialogContent>
        {issued ? (
          <Stack spacing={2} sx={{ mt: 1 }}>
            <Typography variant="body2" color="text.secondary">
              Signed in as <strong>{issued.user.display_name}</strong> (
              {issued.user.email ?? issued.user.username ?? issued.user.id}). This access token
              expires in {Math.round(issued.expires_in / 60)} minutes and can&apos;t be refreshed —
              there&apos;s no one-click handoff into the organization console yet, so paste it into
              a request&apos;s <code>Authorization: Bearer …</code> header to use it.
            </Typography>
            <Stack direction="row" spacing={1}>
              <TextField
                size="small"
                fullWidth
                value={issued.access_token}
                InputProps={{ readOnly: true }}
              />
              <IconButton onClick={copyToken} aria-label="Copy access token">
                <ContentCopyOutlinedIcon fontSize="small" />
              </IconButton>
            </Stack>
          </Stack>
        ) : (
          <Stack spacing={2} sx={{ mt: 1 }}>
            <Typography variant="body2" color="text.secondary">
              Issues a short-lived access token signed in as one of this organization&apos;s users,
              for support. Recorded in both the platform&apos;s and the organization&apos;s own
              audit log — the user isn&apos;t asked in the moment.
            </Typography>
            <TextField
              label="User id or email"
              fullWidth
              size="small"
              value={user}
              onChange={(e) => setUser(e.target.value)}
            />
            <TextField
              label="Reason"
              multiline
              minRows={2}
              fullWidth
              size="small"
              value={reason}
              onChange={(e) => setReason(e.target.value)}
            />
          </Stack>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{issued ? "Done" : "Cancel"}</Button>
        {!issued ? (
          <Button
            variant="contained"
            disabled={!user.trim() || !reason.trim() || mutation.isPending}
            onClick={() => mutation.mutate()}
          >
            {mutation.isPending ? <CircularProgress size={20} /> : "Issue token"}
          </Button>
        ) : null}
      </DialogActions>
    </Dialog>
  );
}

function OrganizationDetailBody({
  organization,
  usage,
  isAdmin,
  onRequestSuspend,
  onRequestImpersonate,
  onChanged,
}: {
  organization: PlatformOrganizationDetail;
  usage: PlatformOrganizationUsage | undefined;
  isAdmin: boolean;
  onRequestSuspend: () => void;
  onRequestImpersonate: () => void;
  onChanged: () => void;
}) {
  const { accessToken } = usePlatformAuth();
  const { showToast } = useToast();

  const reactivateMutation = useMutation({
    mutationFn: () => reactivateOrganization(platformApiOrigin(), accessToken as string, organization.id),
    onSuccess: () => {
      showToast(`${organization.name} reactivated.`, "success");
      onChanged();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not reactivate this organization.", "error");
    },
  });

  return (
    <Stack spacing={3}>
      <Stack direction="row" justifyContent="space-between" alignItems="flex-start">
        <Stack spacing={0.5}>
          <Typography variant="h6" sx={{ fontWeight: 700 }}>
            {organization.name}
          </Typography>
          <Typography variant="body2" color="text.secondary">
            {organization.slug} · {organization.kind} · {organization.country_code}
          </Typography>
        </Stack>
        <StatusChip status={organization.status} />
      </Stack>

      <Stack direction="row" spacing={3} flexWrap="wrap">
        <Stack spacing={0.25}>
          <Typography variant="caption" color="text.secondary">
            Region
          </Typography>
          <Typography variant="body2">{organization.region ?? "—"}</Typography>
        </Stack>
        <Stack spacing={0.25}>
          <Typography variant="caption" color="text.secondary">
            Timezone
          </Typography>
          <Typography variant="body2">{organization.timezone}</Typography>
        </Stack>
        <Stack spacing={0.25}>
          <Typography variant="caption" color="text.secondary">
            Locale
          </Typography>
          <Typography variant="body2">{organization.default_locale}</Typography>
        </Stack>
        <Stack spacing={0.25}>
          <Typography variant="caption" color="text.secondary">
            Created
          </Typography>
          <Typography variant="body2">{new Date(organization.created_at).toLocaleDateString()}</Typography>
        </Stack>
      </Stack>

      <Divider />

      <Stack spacing={1}>
        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
          Domains
        </Typography>
        {organization.domains.length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No domains registered yet.
          </Typography>
        ) : (
          <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
            {organization.domains.map((domain) => (
              <Chip
                key={domain.hostname}
                size="small"
                label={domain.is_primary ? `${domain.hostname} (primary)` : domain.hostname}
                variant={domain.is_primary ? "filled" : "outlined"}
              />
            ))}
          </Stack>
        )}
      </Stack>

      <Divider />

      <Stack spacing={1}>
        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
          Usage
        </Typography>
        {usage ? (
          <Stack direction="row" spacing={3} flexWrap="wrap" useFlexGap>
            {[
              ["Students", usage.student_count.toLocaleString()],
              ["Staff", usage.staff_count.toLocaleString()],
              ["Storage", formatBytes(usage.storage_bytes)],
              ["Live minutes this month", usage.live_minutes_this_month.toLocaleString()],
              ["Live sessions this month", usage.live_sessions_this_month.toLocaleString()],
            ].map(([label, value]) => (
              <Stack key={label} spacing={0.25}>
                <Typography variant="caption" color="text.secondary">
                  {label}
                </Typography>
                <Typography variant="body2">{value}</Typography>
              </Stack>
            ))}
          </Stack>
        ) : (
          <Typography variant="body2" color="text.secondary">
            Usage figures aren&apos;t available yet.
          </Typography>
        )}
      </Stack>

      <Divider />

      <Stack spacing={1}>
        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
          Recent provisioning jobs
        </Typography>
        {organization.recent_provisioning_jobs.length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No provisioning jobs recorded.
          </Typography>
        ) : (
          <Stack spacing={1}>
            {organization.recent_provisioning_jobs.map((job) => (
              <Stack key={job.id} direction="row" spacing={1.5} alignItems="center">
                <StatusChip status={job.status} />
                <Typography variant="caption" color="text.secondary">
                  attempt {job.attempts} · {new Date(job.created_at).toLocaleString()}
                  {job.last_error ? ` · ${job.last_error}` : ""}
                </Typography>
              </Stack>
            ))}
          </Stack>
        )}
      </Stack>

      <Divider />

      <SupportNotesSection organizationId={organization.id} />

      <Divider />

      <Stack direction="row" spacing={1.5} flexWrap="wrap">
        {isAdmin && organization.status === "suspended" ? (
          <Button
            startIcon={<PlayArrowOutlinedIcon />}
            variant="contained"
            disabled={reactivateMutation.isPending}
            onClick={() => reactivateMutation.mutate()}
          >
            Reactivate
          </Button>
        ) : null}
        {isAdmin && organization.status !== "suspended" ? (
          <Button
            startIcon={<BlockOutlinedIcon />}
            color="error"
            variant="outlined"
            onClick={onRequestSuspend}
          >
            Suspend
          </Button>
        ) : null}
        {isAdmin ? (
          <Button
            startIcon={<SwapHorizOutlinedIcon />}
            variant="outlined"
            onClick={onRequestImpersonate}
          >
            Impersonate a user
          </Button>
        ) : null}
      </Stack>
      {!isAdmin ? (
        <Typography variant="caption" color="text.secondary">
          Suspend/reactivate and impersonation need the admin role —
          signed in as support.
        </Typography>
      ) : null}
    </Stack>
  );
}

function OrganizationDetailDialog({
  organizationId,
  summary,
  onClose,
}: {
  organizationId: string;
  summary: PlatformOrganizationSummary;
  onClose: () => void;
}) {
  const { accessToken, me } = usePlatformAuth();
  const queryClient = useQueryClient();
  const [suspending, setSuspending] = useState(false);
  const [impersonating, setImpersonating] = useState(false);

  const detailQuery = useQuery({
    queryKey: ["platform-organization", organizationId, accessToken],
    queryFn: () => getOrganization(platformApiOrigin(), accessToken as string, organizationId),
    enabled: !!accessToken,
  });

  const usageQuery = useQuery({
    queryKey: ["platform-organization-usage", organizationId, accessToken],
    queryFn: () => getOrganizationUsage(platformApiOrigin(), accessToken as string, organizationId),
    enabled: !!accessToken,
  });

  function refreshAndClose() {
    queryClient.invalidateQueries({ queryKey: ["platform-organizations"] });
    queryClient.invalidateQueries({ queryKey: ["platform-organization", organizationId] });
    setSuspending(false);
  }

  const dialogOpen = !suspending && !impersonating;

  return (
    <>
      <Dialog open={dialogOpen} onClose={onClose} fullWidth maxWidth="sm">
        <DialogTitle>{summary.name}</DialogTitle>
        <DialogContent>
          {detailQuery.isPending ? (
            <Stack sx={{ py: 4 }} alignItems="center">
              <Typography variant="body2" color="text.secondary">
                Loading…
              </Typography>
            </Stack>
          ) : detailQuery.error || !detailQuery.data ? (
            <Stack sx={{ py: 4 }} alignItems="center" spacing={1.5}>
              <Typography variant="body2" color="error">
                {detailQuery.error instanceof Error
                  ? detailQuery.error.message
                  : "Could not load this organization."}
              </Typography>
              <Button size="small" onClick={() => detailQuery.refetch()}>
                Try again
              </Button>
            </Stack>
          ) : (
            <OrganizationDetailBody
              organization={detailQuery.data}
              usage={usageQuery.data}
              isAdmin={me?.role === "admin"}
              onRequestSuspend={() => setSuspending(true)}
              onRequestImpersonate={() => setImpersonating(true)}
              onChanged={refreshAndClose}
            />
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={onClose}>Close</Button>
        </DialogActions>
      </Dialog>

      {suspending && detailQuery.data ? (
        <SuspendDialog
          organization={detailQuery.data}
          onClose={() => setSuspending(false)}
          onSuspended={refreshAndClose}
        />
      ) : null}

      {impersonating && detailQuery.data ? (
        <ImpersonateDialog
          organization={detailQuery.data}
          onClose={() => setImpersonating(false)}
        />
      ) : null}
    </>
  );
}

export default function ProvisionerOrganizationsPage() {
  const { accessToken } = usePlatformAuth();
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState("");
  const [viewing, setViewing] = useState<PlatformOrganizationSummary | null>(null);

  const organizationsQuery = useQuery({
    queryKey: ["platform-organizations", accessToken, status, search],
    queryFn: () =>
      listOrganizations(platformApiOrigin(), accessToken as string, {
        status: status || undefined,
        q: search || undefined,
      }),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<PlatformOrganizationSummary>[] = useMemo(
    () => [
      { key: "name", header: "Organization", render: (o) => o.name },
      { key: "slug", header: "Slug", render: (o) => o.slug },
      { key: "kind", header: "Kind", render: (o) => o.kind },
      { key: "country", header: "Country", render: (o) => o.country_code },
      { key: "status", header: "Status", render: (o) => <StatusChip status={o.status} /> },
      {
        key: "created_at",
        header: "Created",
        render: (o) => new Date(o.created_at).toLocaleDateString(),
      },
      {
        key: "view",
        header: "",
        align: "right",
        render: (o) => (
          <Button
            size="small"
            startIcon={<VisibilityOutlinedIcon fontSize="small" />}
            onClick={() => setViewing(o)}
          >
            View
          </Button>
        ),
      },
    ],
    [],
  );

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Organizations
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Every tenant provisioned on this platform.
        </Typography>
      </Stack>

      <Stack direction="row" spacing={2} flexWrap="wrap">
        <TextField
          size="small"
          placeholder="Search by name or slug"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          sx={{ minWidth: 260 }}
          InputProps={{
            startAdornment: (
              <InputAdornment position="start">
                <SearchOutlinedIcon fontSize="small" />
              </InputAdornment>
            ),
          }}
        />
        <TextField
          select
          size="small"
          label="Status"
          value={status}
          onChange={(e) => setStatus(e.target.value)}
          sx={{ minWidth: 180 }}
        >
          {STATUS_OPTIONS.map((option) => (
            <MenuItem key={option} value={option}>
              {option === "" ? "All statuses" : option.replace("_", " ")}
            </MenuItem>
          ))}
        </TextField>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={organizationsQuery.data}
          rowKey={(o) => o.id}
          isLoading={organizationsQuery.isPending}
          error={organizationsQuery.error as Error | null}
          onRetry={() => organizationsQuery.refetch()}
          emptyMessage="No organizations match this filter."
        />
      </GlassCard>

      {viewing ? (
        <OrganizationDetailDialog
          organizationId={viewing.id}
          summary={viewing}
          onClose={() => setViewing(null)}
        />
      ) : null}
    </Stack>
  );
}
