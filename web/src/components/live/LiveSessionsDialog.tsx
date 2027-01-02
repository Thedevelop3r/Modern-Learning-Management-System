"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import Checkbox from "@mui/material/Checkbox";
import FormControlLabel from "@mui/material/FormControlLabel";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import VideocamOutlinedIcon from "@mui/icons-material/VideocamOutlined";
import GroupAddOutlinedIcon from "@mui/icons-material/GroupAddOutlined";
import HourglassEmptyOutlinedIcon from "@mui/icons-material/HourglassEmptyOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import DrawOutlinedIcon from "@mui/icons-material/DrawOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import CollabPanel from "@/components/live/CollabPanel";
import RecordingDialog from "@/components/live/RecordingDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  addCohost,
  admitWaiting,
  createLiveSession,
  deleteLiveSession,
  denyWaiting,
  listCohosts,
  listLiveSessions,
  listWaiting,
  removeCohost,
} from "@/lib/api/liveSessions";
import { ApiError } from "@/lib/api/http";
import type { LiveSession } from "@/lib/api/types";

function CollabDialog({ session, onClose }: { session: LiveSession; onClose: () => void }) {
  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="md">
      <DialogTitle>{session.title} — collaborate</DialogTitle>
      <DialogContent>
        <CollabPanel sessionId={session.id} isHost />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}

function emptyForm() {
  return { title: "", startsAt: "", endsAt: "", recordingEnabled: false, lobbyEnabled: false };
}

function CohostsDialog({ session, onClose }: { session: LiveSession; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [userId, setUserId] = useState("");

  const cohostsQuery = useQuery({
    queryKey: ["live-session-cohosts", session.id, accessToken],
    queryFn: () => listCohosts(clientApiOrigin(), accessToken as string, session.id),
    enabled: !!accessToken,
  });

  function refresh() {
    queryClient.invalidateQueries({ queryKey: ["live-session-cohosts", session.id] });
  }

  const addMutation = useMutation({
    mutationFn: () => addCohost(clientApiOrigin(), accessToken as string, session.id, { user_id: userId }),
    onSuccess: () => {
      setUserId("");
      refresh();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this co-host.", "error");
    },
  });

  const removeMutation = useMutation({
    mutationFn: (id: string) => removeCohost(clientApiOrigin(), accessToken as string, session.id, id),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not remove this co-host.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>{session.title} — co-hosts</DialogTitle>
      <DialogContent>
        <Stack spacing={1.5} sx={{ mt: 1 }}>
          {(cohostsQuery.data ?? []).map((cohost) => (
            <Stack key={cohost.user_id} direction="row" justifyContent="space-between" alignItems="center">
              <Typography variant="body2">{cohost.display_name}</Typography>
              <Button size="small" color="error" onClick={() => removeMutation.mutate(cohost.user_id)}>
                Remove
              </Button>
            </Stack>
          ))}
          {(cohostsQuery.data ?? []).length === 0 ? (
            <Typography variant="body2" color="text.secondary">
              No co-hosts yet.
            </Typography>
          ) : null}
          <Divider />
          <Stack direction="row" spacing={1}>
            <TextField
              size="small"
              fullWidth
              label="User id"
              value={userId}
              onChange={(e) => setUserId(e.target.value)}
            />
            <Button variant="outlined" disabled={!userId.trim() || addMutation.isPending} onClick={() => addMutation.mutate()}>
              Add
            </Button>
          </Stack>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}

function WaitingRoomDialog({ session, onClose }: { session: LiveSession; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const waitingQuery = useQuery({
    queryKey: ["live-session-waiting", session.id, accessToken],
    queryFn: () => listWaiting(clientApiOrigin(), accessToken as string, session.id),
    enabled: !!accessToken,
    refetchInterval: 10_000,
  });

  function refresh() {
    queryClient.invalidateQueries({ queryKey: ["live-session-waiting", session.id] });
  }

  const admitMutation = useMutation({
    mutationFn: (userId: string) => admitWaiting(clientApiOrigin(), accessToken as string, session.id, userId),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not admit this participant.", "error");
    },
  });

  const denyMutation = useMutation({
    mutationFn: (userId: string) => denyWaiting(clientApiOrigin(), accessToken as string, session.id, userId),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not deny this participant.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>{session.title} — waiting room</DialogTitle>
      <DialogContent>
        <Stack spacing={1.5} sx={{ mt: 1 }}>
          {(waitingQuery.data ?? []).map((participant) => (
            <Stack key={participant.user_id} direction="row" justifyContent="space-between" alignItems="center">
              <Typography variant="body2">{participant.display_name}</Typography>
              <Stack direction="row" spacing={1}>
                <Button size="small" onClick={() => admitMutation.mutate(participant.user_id)}>
                  Admit
                </Button>
                <Button size="small" color="error" onClick={() => denyMutation.mutate(participant.user_id)}>
                  Deny
                </Button>
              </Stack>
            </Stack>
          ))}
          {(waitingQuery.data ?? []).length === 0 ? (
            <Typography variant="body2" color="text.secondary">
              Nobody is waiting right now — this list refreshes every 10 seconds.
            </Typography>
          ) : null}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}

export default function LiveSessionsDialog({
  sectionId,
  sectionLabel,
  onClose,
}: {
  sectionId: string;
  sectionLabel: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const router = useRouter();
  const [creating, setCreating] = useState(false);
  const [form, setForm] = useState(emptyForm());
  const [cohostsFor, setCohostsFor] = useState<LiveSession | null>(null);
  const [waitingFor, setWaitingFor] = useState<LiveSession | null>(null);
  const [collabFor, setCollabFor] = useState<LiveSession | null>(null);
  const [recordingFor, setRecordingFor] = useState<LiveSession | null>(null);

  const sessionsQuery = useQuery({
    queryKey: ["live-sessions", sectionId, accessToken],
    queryFn: () => listLiveSessions(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken,
  });

  const createMutation = useMutation({
    mutationFn: () =>
      createLiveSession(clientApiOrigin(), accessToken as string, sectionId, {
        title: form.title,
        starts_at: new Date(form.startsAt).toISOString(),
        ends_at: new Date(form.endsAt).toISOString(),
        recording_enabled: form.recordingEnabled,
        lobby_enabled: form.lobbyEnabled,
      }),
    onSuccess: () => {
      setCreating(false);
      setForm(emptyForm());
      queryClient.invalidateQueries({ queryKey: ["live-sessions", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not schedule this session.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteLiveSession(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["live-sessions", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this session.", "error");
    },
  });

  const columns: DataTableColumn<LiveSession>[] = [
    { key: "title", header: "Title", render: (s) => s.title },
    {
      key: "when",
      header: "When",
      render: (s) => `${new Date(s.starts_at).toLocaleString()} – ${new Date(s.ends_at).toLocaleTimeString()}`,
    },
    {
      key: "flags",
      header: "",
      render: (s) => (
        <Stack direction="row" spacing={0.5}>
          {s.recording_enabled ? <Chip size="small" label="recorded" variant="outlined" /> : null}
          {s.lobby_enabled ? <Chip size="small" label="lobby" variant="outlined" /> : null}
        </Stack>
      ),
    },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (s) => (
        <Stack direction="row" spacing={0.5} justifyContent="flex-end">
          <Button
            size="small"
            startIcon={<VideocamOutlinedIcon fontSize="small" />}
            onClick={() => router.push(`/live/${s.id}`)}
          >
            Join
          </Button>
          <Button size="small" startIcon={<GroupAddOutlinedIcon fontSize="small" />} onClick={() => setCohostsFor(s)}>
            Co-hosts
          </Button>
          <Button size="small" startIcon={<DrawOutlinedIcon fontSize="small" />} onClick={() => setCollabFor(s)}>
            Collaborate
          </Button>
          {s.recording_enabled ? (
            <Button size="small" onClick={() => setRecordingFor(s)}>
              Recording
            </Button>
          ) : null}
          {s.lobby_enabled ? (
            <Button
              size="small"
              startIcon={<HourglassEmptyOutlinedIcon fontSize="small" />}
              onClick={() => setWaitingFor(s)}
            >
              Waiting
            </Button>
          ) : null}
          <Button
            size="small"
            color="error"
            startIcon={<DeleteOutlineOutlinedIcon fontSize="small" />}
            disabled={deleteMutation.isPending}
            onClick={() => deleteMutation.mutate(s.id)}
          >
            Delete
          </Button>
        </Stack>
      ),
    },
  ];

  return (
    <>
      <Dialog
        open={!cohostsFor && !waitingFor && !collabFor && !recordingFor}
        onClose={onClose}
        fullWidth
        maxWidth="md"
      >
        <DialogTitle>{sectionLabel} — live sessions</DialogTitle>
        <DialogContent>
          <Stack spacing={2}>
            <Stack direction="row" justifyContent="flex-end">
              <Button startIcon={<AddOutlinedIcon />} onClick={() => setCreating(true)}>
                Schedule a session
              </Button>
            </Stack>

            <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
              <DataTable
                columns={columns}
                rows={sessionsQuery.data}
                rowKey={(s) => s.id}
                isLoading={sessionsQuery.isPending}
                error={sessionsQuery.error as Error | null}
                onRetry={() => sessionsQuery.refetch()}
                emptyMessage="No live sessions scheduled for this section yet."
              />
            </GlassCard>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={onClose}>Close</Button>
        </DialogActions>
      </Dialog>

      {creating ? (
        <Dialog open onClose={() => setCreating(false)} fullWidth maxWidth="xs">
          <DialogTitle>Schedule a live session</DialogTitle>
          <DialogContent>
            <Stack spacing={2} sx={{ mt: 1 }}>
              <TextField
                label="Title"
                size="small"
                fullWidth
                value={form.title}
                onChange={(e) => setForm((f) => ({ ...f, title: e.target.value }))}
              />
              <TextField
                label="Starts at"
                type="datetime-local"
                size="small"
                fullWidth
                value={form.startsAt}
                onChange={(e) => setForm((f) => ({ ...f, startsAt: e.target.value }))}
                InputLabelProps={{ shrink: true }}
              />
              <TextField
                label="Ends at"
                type="datetime-local"
                size="small"
                fullWidth
                value={form.endsAt}
                onChange={(e) => setForm((f) => ({ ...f, endsAt: e.target.value }))}
                InputLabelProps={{ shrink: true }}
              />
              <Stack direction="row" spacing={2}>
                <FormControlLabel
                  control={
                    <Checkbox
                      checked={form.recordingEnabled}
                      onChange={(e) => setForm((f) => ({ ...f, recordingEnabled: e.target.checked }))}
                    />
                  }
                  label="Record"
                />
                <FormControlLabel
                  control={
                    <Checkbox
                      checked={form.lobbyEnabled}
                      onChange={(e) => setForm((f) => ({ ...f, lobbyEnabled: e.target.checked }))}
                    />
                  }
                  label="Waiting room"
                />
              </Stack>
            </Stack>
          </DialogContent>
          <DialogActions>
            <Button onClick={() => setCreating(false)}>Cancel</Button>
            <Button
              variant="contained"
              disabled={!form.title || !form.startsAt || !form.endsAt || createMutation.isPending}
              onClick={() => createMutation.mutate()}
            >
              Schedule
            </Button>
          </DialogActions>
        </Dialog>
      ) : null}

      {cohostsFor ? <CohostsDialog session={cohostsFor} onClose={() => setCohostsFor(null)} /> : null}
      {waitingFor ? <WaitingRoomDialog session={waitingFor} onClose={() => setWaitingFor(null)} /> : null}
      {collabFor ? <CollabDialog session={collabFor} onClose={() => setCollabFor(null)} /> : null}
      {recordingFor ? (
        <RecordingDialog
          sessionId={recordingFor.id}
          sessionTitle={recordingFor.title}
          canDelete
          onClose={() => setRecordingFor(null)}
        />
      ) : null}
    </>
  );
}
