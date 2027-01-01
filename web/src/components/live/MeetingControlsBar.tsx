"use client";

import Stack from "@mui/material/Stack";
import IconButton from "@mui/material/IconButton";
import Tooltip from "@mui/material/Tooltip";
import MicOutlinedIcon from "@mui/icons-material/MicOutlined";
import MicOffOutlinedIcon from "@mui/icons-material/MicOffOutlined";
import VideocamOutlinedIcon from "@mui/icons-material/VideocamOutlined";
import VideocamOffOutlinedIcon from "@mui/icons-material/VideocamOffOutlined";
import ScreenShareOutlinedIcon from "@mui/icons-material/ScreenShareOutlined";
import StopScreenShareOutlinedIcon from "@mui/icons-material/StopScreenShareOutlined";
import PanToolOutlinedIcon from "@mui/icons-material/PanToolOutlined";
import GroupOutlinedIcon from "@mui/icons-material/GroupOutlined";
import GestureOutlinedIcon from "@mui/icons-material/GestureOutlined";
import CodeOutlinedIcon from "@mui/icons-material/CodeOutlined";
import KeyboardOutlinedIcon from "@mui/icons-material/KeyboardOutlined";
import CallEndOutlinedIcon from "@mui/icons-material/CallEndOutlined";

export type SidePanel = "participants" | "canvas" | "ide" | null;

const focusRingSx = {
  "&:focus-visible": {
    outline: "2px solid",
    outlineColor: "primary.main",
    outlineOffset: 2,
  },
} as const;

export default function MeetingControlsBar({
  canPublish,
  micEnabled,
  camEnabled,
  screenSharing,
  handRaised,
  activePanel,
  onTogglePanel,
  onToggleMic,
  onToggleCam,
  onToggleScreenShare,
  onToggleHand,
  onOpenShortcuts,
  onLeave,
}: {
  canPublish: boolean;
  micEnabled: boolean;
  camEnabled: boolean;
  screenSharing: boolean;
  handRaised: boolean;
  activePanel: SidePanel;
  onTogglePanel: (panel: Exclude<SidePanel, null>) => void;
  onToggleMic: () => void;
  onToggleCam: () => void;
  onToggleScreenShare: () => void;
  onToggleHand: () => void;
  onOpenShortcuts?: () => void;
  onLeave: () => void;
}) {
  const micLabel = micEnabled ? "Mute microphone (M)" : "Unmute microphone (M)";
  const camLabel = camEnabled ? "Turn camera off (V)" : "Turn camera on (V)";
  const shareLabel = screenSharing ? "Stop sharing screen (S)" : "Share screen (S)";
  const handLabel = handRaised ? "Lower hand (H)" : "Raise hand (H)";

  return (
    <Stack
      role="toolbar"
      aria-label="Meeting controls"
      direction="row"
      spacing={1}
      alignItems="center"
      justifyContent="center"
      sx={{ p: 1.5, bgcolor: "background.paper", borderTop: "1px solid", borderColor: "divider" }}
    >
      {canPublish ? (
        <>
          <Tooltip title={micLabel}>
            <IconButton
              aria-label={micLabel}
              aria-pressed={!micEnabled}
              color={micEnabled ? "default" : "error"}
              onClick={onToggleMic}
              sx={focusRingSx}
            >
              {micEnabled ? <MicOutlinedIcon /> : <MicOffOutlinedIcon />}
            </IconButton>
          </Tooltip>
          <Tooltip title={camLabel}>
            <IconButton
              aria-label={camLabel}
              aria-pressed={!camEnabled}
              color={camEnabled ? "default" : "error"}
              onClick={onToggleCam}
              sx={focusRingSx}
            >
              {camEnabled ? <VideocamOutlinedIcon /> : <VideocamOffOutlinedIcon />}
            </IconButton>
          </Tooltip>
          <Tooltip title={shareLabel}>
            <IconButton
              aria-label={shareLabel}
              aria-pressed={screenSharing}
              color={screenSharing ? "primary" : "default"}
              onClick={onToggleScreenShare}
              sx={focusRingSx}
            >
              {screenSharing ? <StopScreenShareOutlinedIcon /> : <ScreenShareOutlinedIcon />}
            </IconButton>
          </Tooltip>
        </>
      ) : (
        <Tooltip title={handLabel}>
          <IconButton
            aria-label={handLabel}
            aria-pressed={handRaised}
            color={handRaised ? "warning" : "default"}
            onClick={onToggleHand}
            sx={focusRingSx}
          >
            <PanToolOutlinedIcon />
          </IconButton>
        </Tooltip>
      )}

      <Tooltip title="Participants">
        <IconButton
          aria-label="Participants panel"
          aria-pressed={activePanel === "participants"}
          color={activePanel === "participants" ? "primary" : "default"}
          onClick={() => onTogglePanel("participants")}
          sx={focusRingSx}
        >
          <GroupOutlinedIcon />
        </IconButton>
      </Tooltip>
      <Tooltip title="Canvas">
        <IconButton
          aria-label="Collaborative canvas panel"
          aria-pressed={activePanel === "canvas"}
          color={activePanel === "canvas" ? "primary" : "default"}
          onClick={() => onTogglePanel("canvas")}
          sx={focusRingSx}
        >
          <GestureOutlinedIcon />
        </IconButton>
      </Tooltip>
      <Tooltip title="IDE">
        <IconButton
          aria-label="Integrated IDE panel"
          aria-pressed={activePanel === "ide"}
          color={activePanel === "ide" ? "primary" : "default"}
          onClick={() => onTogglePanel("ide")}
          sx={focusRingSx}
        >
          <CodeOutlinedIcon />
        </IconButton>
      </Tooltip>

      {onOpenShortcuts ? (
        <Tooltip title="Keyboard shortcuts (?)">
          <IconButton
            aria-label="Keyboard shortcuts"
            onClick={onOpenShortcuts}
            sx={focusRingSx}
          >
            <KeyboardOutlinedIcon />
          </IconButton>
        </Tooltip>
      ) : null}

      <Tooltip title="Leave meeting">
        <IconButton
          aria-label="Leave meeting"
          color="error"
          onClick={onLeave}
          sx={{ ...focusRingSx, ml: 1 }}
        >
          <CallEndOutlinedIcon />
        </IconButton>
      </Tooltip>
    </Stack>
  );
}
