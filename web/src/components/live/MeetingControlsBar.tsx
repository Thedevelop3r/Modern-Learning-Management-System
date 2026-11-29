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
import CallEndOutlinedIcon from "@mui/icons-material/CallEndOutlined";

export type SidePanel = "participants" | "canvas" | "ide" | null;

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
  onLeave: () => void;
}) {
  return (
    <Stack
      direction="row"
      spacing={1}
      alignItems="center"
      justifyContent="center"
      sx={{ p: 1.5, bgcolor: "background.paper", borderTop: "1px solid", borderColor: "divider" }}
    >
      {canPublish ? (
        <>
          <Tooltip title={micEnabled ? "Mute mic" : "Unmute mic"}>
            <IconButton color={micEnabled ? "default" : "error"} onClick={onToggleMic}>
              {micEnabled ? <MicOutlinedIcon /> : <MicOffOutlinedIcon />}
            </IconButton>
          </Tooltip>
          <Tooltip title={camEnabled ? "Turn camera off" : "Turn camera on"}>
            <IconButton color={camEnabled ? "default" : "error"} onClick={onToggleCam}>
              {camEnabled ? <VideocamOutlinedIcon /> : <VideocamOffOutlinedIcon />}
            </IconButton>
          </Tooltip>
          <Tooltip title={screenSharing ? "Stop sharing" : "Share screen"}>
            <IconButton color={screenSharing ? "primary" : "default"} onClick={onToggleScreenShare}>
              {screenSharing ? <StopScreenShareOutlinedIcon /> : <ScreenShareOutlinedIcon />}
            </IconButton>
          </Tooltip>
        </>
      ) : (
        <Tooltip title={handRaised ? "Lower hand" : "Raise hand"}>
          <IconButton color={handRaised ? "warning" : "default"} onClick={onToggleHand}>
            <PanToolOutlinedIcon />
          </IconButton>
        </Tooltip>
      )}

      <Tooltip title="Participants">
        <IconButton
          color={activePanel === "participants" ? "primary" : "default"}
          onClick={() => onTogglePanel("participants")}
        >
          <GroupOutlinedIcon />
        </IconButton>
      </Tooltip>
      <Tooltip title="Canvas">
        <IconButton color={activePanel === "canvas" ? "primary" : "default"} onClick={() => onTogglePanel("canvas")}>
          <GestureOutlinedIcon />
        </IconButton>
      </Tooltip>
      <Tooltip title="IDE">
        <IconButton color={activePanel === "ide" ? "primary" : "default"} onClick={() => onTogglePanel("ide")}>
          <CodeOutlinedIcon />
        </IconButton>
      </Tooltip>

      <Tooltip title="Leave">
        <IconButton color="error" onClick={onLeave} sx={{ ml: 1 }}>
          <CallEndOutlinedIcon />
        </IconButton>
      </Tooltip>
    </Stack>
  );
}
