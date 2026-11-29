"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import LoginOutlinedIcon from "@mui/icons-material/LoginOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  clearBreakoutAssignments,
  joinBreakoutRoom,
  listBreakoutAssignments,
  myBreakoutRoom,
  setBreakoutAssignments,
} from "@/lib/api/liveCollab";
import { ApiError } from "@/lib/api/http";
import type { BreakoutAssignmentInput, JoinRoomResponse } from "@/lib/api/types";

function HostView({ sessionId }: { sessionId: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [userId, setUserId] = useState("");
  const [roomNumber, setRoomNumber] = useState("1");
  // `null` means "no local edits yet — show the server's own list"; once
  // the host edits anything, this takes over until the next successful
  // save/clear resets it back to `null` so it re-derives from the fresh
  // server data instead of two sources of truth drifting apart.
  const [localDraft, setLocalDraft] = useState<BreakoutAssignmentInput[] | null>(null);

  const assignmentsQuery = useQuery({
    queryKey: ["live-breakout-rooms", sessionId, accessToken],
    queryFn: () => listBreakoutAssignments(clientApiOrigin(), accessToken as string, sessionId),
    enabled: !!accessToken,
  });

  const draft =
    localDraft ??
    (assignmentsQuery.data ?? []).map((a) => ({ user_id: a.user_id, room_number: a.room_number }));

  function setDraft(update: (prev: BreakoutAssignmentInput[]) => BreakoutAssignmentInput[]) {
    setLocalDraft(update(draft));
  }

  const saveMutation = useMutation({
    mutationFn: () =>
      setBreakoutAssignments(clientApiOrigin(), accessToken as string, sessionId, { assignments: draft }),
    onSuccess: () => {
      showToast("Breakout rooms updated.", "success");
      setLocalDraft(null);
      queryClient.invalidateQueries({ queryKey: ["live-breakout-rooms", sessionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save these assignments.", "error");
    },
  });

  const clearMutation = useMutation({
    mutationFn: () => clearBreakoutAssignments(clientApiOrigin(), accessToken as string, sessionId),
    onSuccess: () => {
      setLocalDraft(null);
      queryClient.invalidateQueries({ queryKey: ["live-breakout-rooms", sessionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not end breakout mode.", "error");
    },
  });

  function addToDraft() {
    const room = Number(roomNumber);
    if (!userId.trim() || !Number.isInteger(room) || room < 1) return;
    setDraft((prev) => [...prev.filter((a) => a.user_id !== userId.trim()), { user_id: userId.trim(), room_number: room }]);
    setUserId("");
  }

  return (
    <Stack spacing={2}>
      <Typography variant="body2" color="text.secondary">
        Assign participants to numbered breakout rooms; saving replaces every assignment for this
        session at once. There&apos;s no directory search here yet — enter each participant&apos;s
        user id directly, the same way co-hosts are added above.
      </Typography>

      <Stack direction="row" spacing={1}>
        <TextField size="small" fullWidth label="User id" value={userId} onChange={(e) => setUserId(e.target.value)} />
        <TextField
          size="small"
          label="Room #"
          type="number"
          value={roomNumber}
          onChange={(e) => setRoomNumber(e.target.value)}
          sx={{ width: 100 }}
        />
        <Button variant="outlined" startIcon={<AddOutlinedIcon />} onClick={addToDraft}>
          Add
        </Button>
      </Stack>

      <Stack spacing={1}>
        {draft.length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No assignments yet.
          </Typography>
        ) : (
          draft
            .slice()
            .sort((a, b) => a.room_number - b.room_number)
            .map((a) => (
              <Stack key={a.user_id} direction="row" justifyContent="space-between" alignItems="center">
                <Chip size="small" label={`Room ${a.room_number}`} variant="outlined" />
                <Typography variant="body2" sx={{ flex: 1, ml: 1 }}>
                  {a.user_id}
                </Typography>
                <Button
                  size="small"
                  color="error"
                  onClick={() => setDraft((prev) => prev.filter((x) => x.user_id !== a.user_id))}
                >
                  <DeleteOutlineOutlinedIcon fontSize="small" />
                </Button>
              </Stack>
            ))
        )}
      </Stack>

      <Divider />

      <Stack direction="row" justifyContent="space-between">
        <Button color="error" disabled={clearMutation.isPending} onClick={() => clearMutation.mutate()}>
          End breakout mode
        </Button>
        <Button
          variant="contained"
          disabled={saveMutation.isPending || assignmentsQuery.isPending}
          onClick={() => saveMutation.mutate()}
        >
          Save assignments
        </Button>
      </Stack>
    </Stack>
  );
}

function ViewerView({ sessionId }: { sessionId: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [joined, setJoined] = useState<JoinRoomResponse | null>(null);

  const roomQuery = useQuery({
    queryKey: ["my-breakout-room", sessionId, accessToken],
    queryFn: () => myBreakoutRoom(clientApiOrigin(), accessToken as string, sessionId),
    enabled: !!accessToken,
    refetchInterval: 10_000,
  });

  const joinMutation = useMutation({
    mutationFn: (roomNumber: number) =>
      joinBreakoutRoom(clientApiOrigin(), accessToken as string, sessionId, roomNumber),
    onSuccess: setJoined,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not join that breakout room.", "error");
    },
  });

  if (roomQuery.isPending) {
    return (
      <Typography variant="body2" color="text.secondary">
        Checking for a breakout room assignment…
      </Typography>
    );
  }

  if (roomQuery.data == null) {
    return (
      <Typography variant="body2" color="text.secondary">
        You haven&apos;t been assigned a breakout room yet — this refreshes every 10 seconds.
      </Typography>
    );
  }

  if (joined) {
    return (
      <Stack spacing={1} sx={{ p: 2, bgcolor: "action.hover", borderRadius: 1 }}>
        <Typography variant="body2" sx={{ fontWeight: 600 }}>
          Connected to breakout room {roomQuery.data} as {joined.role} — room &quot;{joined.room}&quot;
        </Typography>
        <Button size="small" onClick={() => setJoined(null)} sx={{ alignSelf: "flex-start" }}>
          Dismiss
        </Button>
      </Stack>
    );
  }

  return (
    <Stack spacing={1.5}>
      <Typography variant="body2">You&apos;ve been assigned to breakout room {roomQuery.data}.</Typography>
      <Button
        startIcon={<LoginOutlinedIcon />}
        variant="contained"
        sx={{ alignSelf: "flex-start" }}
        disabled={joinMutation.isPending}
        onClick={() => joinMutation.mutate(roomQuery.data as number)}
      >
        Join breakout room
      </Button>
    </Stack>
  );
}

export default function BreakoutRoomsPanel({ sessionId, isHost }: { sessionId: string; isHost: boolean }) {
  return isHost ? <HostView sessionId={sessionId} /> : <ViewerView sessionId={sessionId} />;
}
