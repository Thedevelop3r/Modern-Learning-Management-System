"use client";

import Paper, { type PaperProps } from "@mui/material/Paper";
import { alpha, type Theme } from "@mui/material/styles";

type GlassCardProps = PaperProps & { hoverLift?: boolean };

/** The app's signature surface: frosted glass, hairline border, soft depth. */
export default function GlassCard({ hoverLift = false, sx, children, ...rest }: GlassCardProps) {
  return (
    <Paper
      elevation={0}
      sx={[
        (theme: Theme) => ({
          position: "relative",
          borderRadius: 3,
          border: "1px solid",
          borderColor:
            theme.palette.mode === "dark" ? "rgba(255,255,255,0.08)" : "rgba(15,23,42,0.08)",
          background:
            theme.palette.mode === "dark" ? "rgba(255,255,255,0.045)" : "rgba(255,255,255,0.72)",
          backdropFilter: "blur(20px)",
          WebkitBackdropFilter: "blur(20px)",
          boxShadow:
            theme.palette.mode === "dark"
              ? `0 1px 0 0 ${alpha("#fff", 0.06)} inset, 0 20px 50px -24px rgba(0,0,0,0.6)`
              : "0 1px 0 0 rgba(255,255,255,0.8) inset, 0 20px 40px -28px rgba(15,23,42,0.18)",
          transition: "transform 220ms ease, box-shadow 220ms ease, border-color 220ms ease",
          ...(hoverLift && {
            cursor: "default",
            "&:hover": {
              transform: "translateY(-3px)",
              borderColor: alpha(theme.palette.primary.main, 0.4),
              boxShadow: `0 1px 0 0 ${alpha("#fff", 0.08)} inset, 0 24px 60px -20px ${alpha(
                theme.palette.primary.main,
                0.35,
              )}`,
            },
          }),
        }),
        ...(Array.isArray(sx) ? sx : [sx]),
      ]}
      {...rest}
    >
      {children}
    </Paper>
  );
}
