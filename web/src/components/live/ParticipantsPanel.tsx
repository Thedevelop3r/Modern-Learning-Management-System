"use client";

import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import IconButton from "@mui/material/IconButton";
import Chip from "@mui/material/Chip";
import Tooltip from "@mui/material/Tooltip";
import MicOutlinedIcon from "@mui/icons-material/MicOutlined";
import MicOffOutlinedIcon from "@mui/icons-material/MicOffOutlined";
import RecordVoiceOverOutlinedIcon from "@mui/icons-material/RecordVoiceOverOutlined";
import PersonRemoveOutlinedIcon from "@mui/icons-material/PersonRemoveOutlined";
import PanToolOutlinedIcon from "@mui/icons-material/PanToolOutlined";
import UserAvatar from "@/components/ui/UserAvatar";
import type { ParticipantInfo, SfuRole } from "@/lib/live/protocol";

export default function ParticipantsPanel({
  myParticipantId,
  myRole,
  isHost,
  participants,
  raisedHands,
  onSetRole,
  onMute,
  onRemove,
}: {
  myParticipantId: number | null;
  myRole: SfuRole | null;
  isHost: boolean;
  participants: ParticipantInfo[];
  raisedHands: Set<number>;
  onSetRole: (participantId: number, role: SfuRole) => void;
  onMute: (participantId: number, kind: "audio" | "video", muted: boolean) => void;
  onRemove: (participantId: number) => void;
}) {
  const everyone = [
    ...(myParticipantId != null && myRole
      ? [{ participant_id: myParticipantId, user_id: "", display_name: "You", role: myRole }]
      : []),
    ...participants,
  ];

  return (
    <Stack spacing={1} sx={{ p: 1.5, overflowY: "auto", height: "100%" }}>
      <Typography variant="subtitle2" sx={{ fontWeight: 700, px: 0.5 }}>
        Participants ({everyone.length})
      </Typography>
      {everyone.map((p) => {
        const isSelf = p.participant_id === myParticipantId;
        return (
          <Stack
            key={p.participant_id}
            direction="row"
            alignItems="center"
            justifyContent="space-between"
            sx={{ p: 1, borderRadius: 1, "&:hover": { bgcolor: "action.hover" } }}
          >
            <Stack direction="row" spacing={1} alignItems="center" sx={{ minWidth: 0 }}>
              <UserAvatar userId={p.user_id || undefined} name={p.display_name} size={24} />
              {raisedHands.has(p.participant_id) ? (
                <PanToolOutlinedIcon sx={{ fontSize: 16, color: "#FBBF24" }} />
              ) : null}
              <Typography variant="body2" noWrap sx={{ fontWeight: isSelf ? 700 : 400 }}>
                {p.display_name}
              </Typography>
              <Chip size="small" variant="outlined" label={p.role} sx={{ height: 20, fontSize: 11 }} />
            </Stack>
            {isHost && !isSelf ? (
              <Stack direction="row" spacing={0.25}>
                <Tooltip title="Mute mic">
                  <IconButton size="small" onClick={() => onMute(p.participant_id, "audio", true)}>
                    <MicOffOutlinedIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
                {p.role === "viewer" ? (
                  <Tooltip title="Make speaker">
                    <IconButton size="small" onClick={() => onSetRole(p.participant_id, "speaker")}>
                      <RecordVoiceOverOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                ) : (
                  <Tooltip title="Make viewer">
                    <IconButton size="small" onClick={() => onSetRole(p.participant_id, "viewer")}>
                      <MicOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                )}
                <Tooltip title="Remove">
                  <IconButton size="small" color="error" onClick={() => onRemove(p.participant_id)}>
                    <PersonRemoveOutlinedIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              </Stack>
            ) : null}
          </Stack>
        );
      })}
    </Stack>
  );
}
