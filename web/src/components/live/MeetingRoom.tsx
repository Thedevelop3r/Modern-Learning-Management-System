"use client";

import { useEffect, useState } from "react";
import dynamic from "next/dynamic";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import IconButton from "@mui/material/IconButton";
import Tooltip from "@mui/material/Tooltip";
import CloseOutlinedIcon from "@mui/icons-material/CloseOutlined";
import VideoTile from "@/components/live/VideoTile";
import ParticipantsPanel from "@/components/live/ParticipantsPanel";
import CollabPanel from "@/components/live/CollabPanel";
import MeetingControlsBar, { type SidePanel } from "@/components/live/MeetingControlsBar";
import { useSfuSession } from "@/lib/live/useSfuSession";
import type { JoinRoomResponse } from "@/lib/api/types";

// Monaco touches `window` as soon as it's imported, so the IDE panel must
// never be rendered on the server: a static import made the whole
// /live/[sessionId] page fail its server render with "window is not defined".
const IdePanel = dynamic(() => import("@/components/live/IdePanel"), {
  ssr: false,
  loading: () => (
    <Stack sx={{ alignItems: "center", py: 4 }}>
      <CircularProgress size={24} />
    </Stack>
  ),
});

function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (target.isContentEditable) return true;
  return !!target.closest(".monaco-editor");
}

const KEYBOARD_SHORTCUTS = [
  { key: "M", action: "Mute or unmute microphone (hosts and speakers)" },
  { key: "V", action: "Turn camera on or off (hosts and speakers)" },
  { key: "S", action: "Start or stop screen sharing (hosts and speakers)" },
  { key: "H", action: "Raise or lower hand (viewers)" },
  { key: "?", action: "Show or hide this keyboard shortcuts dialog" },
  { key: "Esc", action: "Close open side panel or dialog" },
];

export default function MeetingRoom({
  sessionId,
  sessionTitle,
  joinInfo,
  recordingEnabled = false,
  onLeave,
}: {
  sessionId: string;
  sessionTitle: string;
  joinInfo: JoinRoomResponse;
  recordingEnabled?: boolean;
  onLeave: () => void;
}) {
  const session = useSfuSession(joinInfo);
  const [activePanel, setActivePanel] = useState<SidePanel>(null);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const isHost = session.myRole === "host";
  const canPublish = session.myRole === "host" || session.myRole === "speaker";
  const handRaised = session.myParticipantId != null && session.raisedHands.has(session.myParticipantId);

  function togglePanel(panel: Exclude<SidePanel, null>) {
    setActivePanel((prev) => (prev === panel ? null : panel));
  }

  function handleLeave() {
    session.leave();
    onLeave();
  }

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      if (isTypingTarget(event.target)) return;

      if (event.key === "Escape") {
        if (shortcutsOpen) {
          setShortcutsOpen(false);
        } else if (activePanel) {
          setActivePanel(null);
        }
        return;
      }

      if (event.key === "?") {
        event.preventDefault();
        setShortcutsOpen((prev) => !prev);
        return;
      }

      const lower = event.key.toLowerCase();
      if (lower === "m" && canPublish) {
        event.preventDefault();
        session.toggleMic();
      } else if (lower === "v" && canPublish) {
        event.preventDefault();
        session.toggleCam();
      } else if (lower === "s" && canPublish) {
        event.preventDefault();
        if (session.screenSharing) {
          session.stopScreenShare();
        } else {
          void session.startScreenShare();
        }
      } else if (lower === "h" && !canPublish) {
        event.preventDefault();
        session.raiseHand(!handRaised);
      }
    }

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [canPublish, handRaised, activePanel, shortcutsOpen, session]);

  const pinnedScreen = session.screenSharing
    ? { label: "Your screen", stream: session.localScreenStream }
    : (() => {
        const entry = [...session.remoteScreenStreams.entries()][0];
        if (!entry) return null;
        const [participantId, stream] = entry;
        const owner = session.participants.find((p) => p.participant_id === participantId);
        return { label: `${owner?.display_name ?? "Someone"}'s screen`, stream };
      })();

  return (
    <Stack sx={{ height: "100dvh", bgcolor: "#0b0d14" }}>
      <Stack
        direction="row"
        alignItems="center"
        justifyContent="space-between"
        sx={{ px: 2, py: 1.5, color: "#fff" }}
      >
        <Stack>
          <Stack direction="row" spacing={1.25} alignItems="center">
            <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
              {sessionTitle}
            </Typography>
            {recordingEnabled ? (
              <Stack
                direction="row"
                spacing={0.75}
                alignItems="center"
                role="status"
                aria-label="This session is being recorded"
                sx={{
                  px: 1,
                  py: 0.25,
                  borderRadius: 99,
                  bgcolor: "rgba(239, 68, 68, 0.2)",
                  border: "1px solid rgba(239, 68, 68, 0.6)",
                }}
              >
                <Box
                  sx={{
                    width: 8,
                    height: 8,
                    borderRadius: "50%",
                    bgcolor: "#EF4444",
                  }}
                />
                <Typography
                  variant="caption"
                  sx={{ color: "#FCA5A5", fontWeight: 700, letterSpacing: "0.02em" }}
                >
                  Recording
                </Typography>
              </Stack>
            ) : null}
          </Stack>
          <Typography variant="caption" sx={{ color: "grey.500" }}>
            {session.status === "connecting"
              ? "Connecting…"
              : `${session.participants.length + 1} in the room`}
          </Typography>
        </Stack>
        <Tooltip title="Leave meeting">
          <IconButton
            aria-label="Leave meeting"
            onClick={handleLeave}
            sx={{
              color: "#fff",
              "&:focus-visible": { outline: "2px solid #818CF8", outlineOffset: 2 },
            }}
          >
            <CloseOutlinedIcon />
          </IconButton>
        </Tooltip>
      </Stack>

      {session.errorMessage ? (
        <Box sx={{ px: 2, pb: 1 }}>
          <Typography variant="body2" sx={{ color: "#F87171" }}>
            {session.errorMessage}
          </Typography>
        </Box>
      ) : null}

      <Stack direction="row" sx={{ flex: 1, minHeight: 0 }}>
        <Box sx={{ flex: 1, p: 2, overflowY: "auto" }}>
          {pinnedScreen ? (
            <Stack spacing={2} sx={{ height: "100%" }}>
              <Box sx={{ flex: 1 }}>
                <VideoTile stream={pinnedScreen.stream} label={pinnedScreen.label} muteSelf />
              </Box>
              <Box
                sx={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fill, minmax(160px, 1fr))",
                  gap: 1,
                  maxHeight: 140,
                }}
              >
                <VideoTile
                  stream={session.localStream}
                  label="You"
                  muteSelf
                  micOff={!session.micEnabled}
                  videoHidden={!session.camEnabled}
                  networkQuality={session.localNetworkQuality}
                />
                {session.participants.map((p) => (
                  <VideoTile
                    key={p.participant_id}
                    stream={session.remoteCameraStreams.get(p.participant_id) ?? null}
                    label={p.display_name}
                    speaking={session.activeSpeakers.has(p.participant_id)}
                    handRaised={session.raisedHands.has(p.participant_id)}
                    networkQuality={session.participantQuality.get(p.participant_id)}
                  />
                ))}
              </Box>
            </Stack>
          ) : (
            <Box
              sx={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fill, minmax(260px, 1fr))",
                gap: 2,
              }}
            >
              <VideoTile
                stream={session.localStream}
                label="You"
                muteSelf
                micOff={!session.micEnabled}
                videoHidden={!session.camEnabled}
                networkQuality={session.localNetworkQuality}
              />
              {session.participants.map((p) => (
                <VideoTile
                  key={p.participant_id}
                  stream={session.remoteCameraStreams.get(p.participant_id) ?? null}
                  label={p.display_name}
                  speaking={session.activeSpeakers.has(p.participant_id)}
                  handRaised={session.raisedHands.has(p.participant_id)}
                  networkQuality={session.participantQuality.get(p.participant_id)}
                />
              ))}
            </Box>
          )}
        </Box>

        {activePanel ? (
          <Box
            sx={{
              width: { xs: "100%", sm: 380 },
              bgcolor: "background.paper",
              borderLeft: "1px solid",
              borderColor: "divider",
              overflowY: "auto",
            }}
          >
            {activePanel === "participants" ? (
              <ParticipantsPanel
                myParticipantId={session.myParticipantId}
                myRole={session.myRole}
                isHost={isHost}
                participants={session.participants}
                raisedHands={session.raisedHands}
                onSetRole={session.setParticipantRole}
                onMute={session.muteParticipant}
                onRemove={session.removeParticipant}
              />
            ) : null}
            {activePanel === "canvas" ? (
              <Box sx={{ p: 1.5 }}>
                <CollabPanel sessionId={sessionId} isHost={isHost} />
              </Box>
            ) : null}
            {activePanel === "ide" ? (
              <Box sx={{ p: 1.5 }}>
                <IdePanel sessionId={sessionId} isHost={isHost} />
              </Box>
            ) : null}
          </Box>
        ) : null}
      </Stack>

      <MeetingControlsBar
        canPublish={canPublish}
        micEnabled={session.micEnabled}
        camEnabled={session.camEnabled}
        screenSharing={session.screenSharing}
        handRaised={handRaised}
        activePanel={activePanel}
        onTogglePanel={togglePanel}
        onToggleMic={session.toggleMic}
        onToggleCam={session.toggleCam}
        onToggleScreenShare={() => (session.screenSharing ? session.stopScreenShare() : session.startScreenShare())}
        onToggleHand={() => session.raiseHand(!handRaised)}
        onOpenShortcuts={() => setShortcutsOpen(true)}
        onLeave={handleLeave}
      />

      <Dialog
        open={shortcutsOpen}
        onClose={() => setShortcutsOpen(false)}
        aria-labelledby="meeting-shortcuts-title"
        maxWidth="xs"
        fullWidth
      >
        <DialogTitle id="meeting-shortcuts-title">Keyboard shortcuts</DialogTitle>
        <DialogContent dividers>
          <Stack spacing={1.25}>
            {KEYBOARD_SHORTCUTS.map((item) => (
              <Stack
                key={item.key}
                direction="row"
                alignItems="center"
                justifyContent="space-between"
                spacing={2}
              >
                <Typography variant="body2">{item.action}</Typography>
                <Box
                  component="kbd"
                  sx={{
                    px: 1,
                    py: 0.25,
                    borderRadius: 1,
                    border: "1px solid",
                    borderColor: "divider",
                    fontFamily: "monospace",
                    fontSize: "0.75rem",
                    fontWeight: 700,
                    flexShrink: 0,
                  }}
                >
                  {item.key}
                </Box>
              </Stack>
            ))}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setShortcutsOpen(false)}>Close</Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
