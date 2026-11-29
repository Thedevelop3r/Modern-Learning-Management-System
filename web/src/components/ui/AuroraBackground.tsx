"use client";

import Box from "@mui/material/Box";

/**
 * Decorative, GPU-cheap animated gradient blobs behind the page content.
 * Pure CSS (no canvas/WebGL) — fixed position, pointer-events disabled,
 * opacity tuned down hard in light mode where glow reads as muddy rather
 * than techy.
 */
export default function AuroraBackground() {
  return (
    <Box
      aria-hidden
      sx={{
        position: "fixed",
        inset: 0,
        zIndex: -1,
        overflow: "hidden",
        pointerEvents: "none",
      }}
    >
      <Box
        sx={(theme) => ({
          position: "absolute",
          top: "-10%",
          left: "-10%",
          width: "60vw",
          height: "60vw",
          maxWidth: 900,
          maxHeight: 900,
          borderRadius: "50%",
          background:
            "radial-gradient(circle at 30% 30%, rgba(99,102,241,0.55), transparent 70%)",
          filter: "blur(60px)",
          opacity: theme.palette.mode === "dark" ? 0.55 : 0.18,
          animation: "aurora-drift-a 22s ease-in-out infinite",
        })}
      />
      <Box
        sx={(theme) => ({
          position: "absolute",
          bottom: "-15%",
          right: "-10%",
          width: "55vw",
          height: "55vw",
          maxWidth: 820,
          maxHeight: 820,
          borderRadius: "50%",
          background:
            "radial-gradient(circle at 70% 70%, rgba(34,211,238,0.45), transparent 70%)",
          filter: "blur(70px)",
          opacity: theme.palette.mode === "dark" ? 0.5 : 0.16,
          animation: "aurora-drift-b 26s ease-in-out infinite",
        })}
      />
      <Box
        sx={(theme) => ({
          position: "absolute",
          inset: 0,
          background:
            theme.palette.mode === "dark"
              ? "radial-gradient(circle at 50% 0%, transparent 0%, #0a0b10 75%)"
              : "radial-gradient(circle at 50% 0%, transparent 0%, #f6f7fb 75%)",
        })}
      />
    </Box>
  );
}
