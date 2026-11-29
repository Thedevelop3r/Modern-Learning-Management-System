"use client";

import { useState } from "react";
import dynamic from "next/dynamic";
import Box from "@mui/material/Box";
import CircularProgress from "@mui/material/CircularProgress";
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

export default function MeetingRoom({
  sessionId,
  sessionTitle,
  joinInfo,
  onLeave,
}: {
  sessionId: string;
  sessionTitle: string;
  joinInfo: JoinRoomResponse;
  onLeave: () => void;
}) {
  const session = useSfuSession(joinInfo);
  const [activePanel, setActivePanel] = useState<SidePanel>(null);
  const isHost = session.myRole === "host";
  const canPublish = session.myRole === "host" || session.myRole === "speaker";

  function togglePanel(panel: Exclude<SidePanel, null>) {
    setActivePanel((prev) => (prev === panel ? null : panel));
  }

  function handleLeave() {
    session.leave();
    onLeave();
  }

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
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            {sessionTitle}
          </Typography>
          <Typography variant="caption" sx={{ color: "grey.500" }}>
            {session.status === "connecting"
              ? "Connecting…"
              : `${session.participants.length + 1} in the room`}
          </Typography>
        </Stack>
        <Tooltip title="Leave">
          <IconButton onClick={handleLeave} sx={{ color: "#fff" }}>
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
                />
                {session.participants.map((p) => (
                  <VideoTile
                    key={p.participant_id}
                    stream={session.remoteCameraStreams.get(p.participant_id) ?? null}
                    label={p.display_name}
                    speaking={session.activeSpeakers.has(p.participant_id)}
                    handRaised={session.raisedHands.has(p.participant_id)}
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
              />
              {session.participants.map((p) => (
                <VideoTile
                  key={p.participant_id}
                  stream={session.remoteCameraStreams.get(p.participant_id) ?? null}
                  label={p.display_name}
                  speaking={session.activeSpeakers.has(p.participant_id)}
                  handRaised={session.raisedHands.has(p.participant_id)}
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
        handRaised={session.myParticipantId != null && session.raisedHands.has(session.myParticipantId)}
        activePanel={activePanel}
        onTogglePanel={togglePanel}
        onToggleMic={session.toggleMic}
        onToggleCam={session.toggleCam}
        onToggleScreenShare={() => (session.screenSharing ? session.stopScreenShare() : session.startScreenShare())}
        onToggleHand={() =>
          session.raiseHand(!(session.myParticipantId != null && session.raisedHands.has(session.myParticipantId)))
        }
        onLeave={handleLeave}
      />
    </Stack>
  );
}
