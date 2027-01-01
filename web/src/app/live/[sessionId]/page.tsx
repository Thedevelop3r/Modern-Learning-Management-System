"use client";

import { useEffect, useRef, useState } from "react";
import { useParams, useRouter } from "next/navigation";
import { useMutation, useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import GlassCard from "@/components/ui/GlassCard";
import MeetingRoom from "@/components/live/MeetingRoom";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { getLiveSession, joinLiveSession } from "@/lib/api/liveSessions";
import { ApiError } from "@/lib/api/http";

/**
 * Full-page meeting experience — not under any persona's `AppShell`
 * (no sidebar/topbar chrome makes sense around a video call). Works for
 * both a host and a viewer: `POST .../join` itself decides the role,
 * same endpoint either way.
 */
export default function LiveMeetingPage() {
  const params = useParams<{ sessionId: string }>();
  const sessionId = params.sessionId;
  const router = useRouter();
  const { accessToken, restore } = useAuth();

  // Opened directly (a shared link, a reload, a new tab): the access token
  // lives only in memory, so sign back in from the refresh cookie first.
  const [signedOut, setSignedOut] = useState(false);
  useEffect(() => {
    if (accessToken) return;
    let cancelled = false;
    restore().then((ok) => {
      if (!cancelled && !ok) setSignedOut(true);
    });
    return () => {
      cancelled = true;
    };
    // Only on arrival; a later sign-out isn't this page's to handle.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const sessionQuery = useQuery({
    queryKey: ["live-session", sessionId, accessToken],
    queryFn: () => getLiveSession(clientApiOrigin(), accessToken as string, sessionId),
    enabled: !!accessToken,
  });

  const joinMutation = useMutation({
    mutationFn: () => joinLiveSession(clientApiOrigin(), accessToken as string, sessionId),
  });

  const joinedForRef = useRef<string | null>(null);
  useEffect(() => {
    if (!accessToken || joinedForRef.current === sessionId) return;
    joinedForRef.current = sessionId;
    joinMutation.mutate();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [accessToken, sessionId]);

  function leave() {
    router.back();
  }

  if (signedOut && !accessToken) {
    return (
      <Stack sx={{ height: "100dvh", alignItems: "center", justifyContent: "center", gap: 2, p: 3 }}>
        <GlassCard sx={{ p: 3, maxWidth: 420, textAlign: "center" }}>
          <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 1 }}>
            Sign in to join
          </Typography>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
            Your session has ended. Sign in again to join this live class.
          </Typography>
          <Button variant="contained" href={`/?next=${encodeURIComponent(`/live/${sessionId}`)}`}>
            Sign in
          </Button>
        </GlassCard>
      </Stack>
    );
  }

  if (joinMutation.isIdle || joinMutation.isPending || sessionQuery.isPending) {
    return (
      <Stack sx={{ height: "100dvh", alignItems: "center", justifyContent: "center", gap: 2 }}>
        <CircularProgress />
        <Typography variant="body2" color="text.secondary">
          Joining…
        </Typography>
      </Stack>
    );
  }

  if (joinMutation.isError) {
    return (
      <Stack sx={{ height: "100dvh", alignItems: "center", justifyContent: "center", gap: 2, p: 3 }}>
        <GlassCard sx={{ p: 3, maxWidth: 420, textAlign: "center" }}>
          <Typography variant="body2" color="error" sx={{ mb: 2 }}>
            {joinMutation.error instanceof ApiError
              ? joinMutation.error.message
              : "Could not join this session."}
          </Typography>
          <Stack direction="row" spacing={1} justifyContent="center">
            <Button onClick={() => joinMutation.mutate()}>Try again</Button>
            <Button variant="outlined" onClick={leave}>
              Back
            </Button>
          </Stack>
        </GlassCard>
      </Stack>
    );
  }

  const outcome = joinMutation.data;
  if (outcome?.kind === "pending") {
    return (
      <Stack sx={{ height: "100dvh", alignItems: "center", justifyContent: "center", gap: 2, p: 3 }}>
        <GlassCard sx={{ p: 3, maxWidth: 420, textAlign: "center" }}>
          <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 1 }}>
            Waiting for the host
          </Typography>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
            You&apos;re in the lobby — the host needs to admit you before you can join.
          </Typography>
          <Stack direction="row" spacing={1} justifyContent="center">
            <Button variant="contained" onClick={() => joinMutation.mutate()}>
              Check again
            </Button>
            <Button variant="outlined" onClick={leave}>
              Leave lobby
            </Button>
          </Stack>
        </GlassCard>
      </Stack>
    );
  }

  if (outcome?.kind === "ready") {
    return (
      <MeetingRoom
        sessionId={sessionId}
        sessionTitle={sessionQuery.data?.title ?? "Live session"}
        joinInfo={outcome.room}
        recordingEnabled={sessionQuery.data?.recording_enabled ?? false}
        onLeave={leave}
      />
    );
  }

  return null;
}
