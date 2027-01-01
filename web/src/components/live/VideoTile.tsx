"use client";

import { useEffect, useRef } from "react";
import Box from "@mui/material/Box";
import Tooltip from "@mui/material/Tooltip";
import Typography from "@mui/material/Typography";
import Stack from "@mui/material/Stack";
import MicOffOutlinedIcon from "@mui/icons-material/MicOffOutlined";
import PanToolOutlinedIcon from "@mui/icons-material/PanToolOutlined";
import PersonOutlinedIcon from "@mui/icons-material/PersonOutlined";
import SignalCellularAltIcon from "@mui/icons-material/SignalCellularAlt";
import SignalCellularAlt2BarIcon from "@mui/icons-material/SignalCellularAlt2Bar";
import SignalCellularAlt1BarIcon from "@mui/icons-material/SignalCellularAlt1Bar";
import type { NetworkQuality } from "@/lib/live/useSfuSession";

const QUALITY_META: Record<
  Exclude<NetworkQuality, "unknown">,
  { label: string; color: string; Icon: typeof SignalCellularAltIcon }
> = {
  good: { label: "Good connection", color: "#22C55E", Icon: SignalCellularAltIcon },
  fair: { label: "Fair connection", color: "#F59E0B", Icon: SignalCellularAlt2BarIcon },
  poor: { label: "Poor connection", color: "#EF4444", Icon: SignalCellularAlt1BarIcon },
};

export default function VideoTile({
  stream,
  label,
  muteSelf = false,
  speaking = false,
  videoHidden = false,
  handRaised = false,
  micOff = false,
  networkQuality = "unknown",
}: {
  stream: MediaStream | null;
  label: string;
  /** The local preview tile must mute its own `<video>` to avoid echo. */
  muteSelf?: boolean;
  speaking?: boolean;
  /** No camera track, or the SFU paused it (outside the last-N). */
  videoHidden?: boolean;
  handRaised?: boolean;
  micOff?: boolean;
  networkQuality?: NetworkQuality;
}) {
  const videoRef = useRef<HTMLVideoElement | null>(null);

  useEffect(() => {
    if (videoRef.current && videoRef.current.srcObject !== stream) {
      videoRef.current.srcObject = stream;
    }
  }, [stream]);

  const hasVideo = !videoHidden && !!stream?.getVideoTracks().length;
  const qualityMeta = networkQuality !== "unknown" ? QUALITY_META[networkQuality] : null;

  return (
    <Box
      sx={{
        position: "relative",
        bgcolor: "#111",
        borderRadius: 2,
        overflow: "hidden",
        aspectRatio: "16 / 9",
        outline: speaking ? "3px solid #4caf50" : "none",
        outlineOffset: "-3px",
      }}
    >
      <video
        ref={videoRef}
        autoPlay
        playsInline
        muted={muteSelf}
        style={{
          width: "100%",
          height: "100%",
          objectFit: "cover",
          visibility: hasVideo ? "visible" : "hidden",
        }}
      />
      {!hasVideo ? (
        <Box sx={{ position: "absolute", inset: 0, display: "grid", placeItems: "center", color: "grey.600" }}>
          <PersonOutlinedIcon sx={{ fontSize: 48 }} />
        </Box>
      ) : null}
      {qualityMeta ? (
        <Tooltip title={qualityMeta.label}>
          <Box
            aria-label={qualityMeta.label}
            sx={{
              position: "absolute",
              top: 6,
              right: 8,
              display: "grid",
              placeItems: "center",
              bgcolor: "rgba(0,0,0,0.55)",
              borderRadius: 1,
              p: 0.25,
              color: qualityMeta.color,
            }}
          >
            <qualityMeta.Icon sx={{ fontSize: 16 }} />
          </Box>
        </Tooltip>
      ) : null}
      <Stack
        direction="row"
        spacing={0.5}
        alignItems="center"
        sx={{
          position: "absolute",
          left: 8,
          bottom: 6,
          color: "#fff",
          textShadow: "0 1px 2px #000",
        }}
      >
        {micOff ? <MicOffOutlinedIcon sx={{ fontSize: 16 }} /> : null}
        {handRaised ? <PanToolOutlinedIcon sx={{ fontSize: 16, color: "#FBBF24" }} /> : null}
        <Typography variant="caption" sx={{ fontWeight: 600 }}>
          {label}
        </Typography>
      </Stack>
    </Box>
  );
}
