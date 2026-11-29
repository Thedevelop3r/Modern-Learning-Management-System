import { keyframes } from "@emotion/react";
import Box from "@mui/material/Box";
import type { SxProps, Theme } from "@mui/material/styles";

const fadeUp = (distance: number, scale: number) => keyframes`
  from {
    opacity: 0;
    transform: translateY(${distance}px) scale(${scale});
  }
  to {
    opacity: 1;
    transform: none;
  }
`;

/**
 * Fades its children in while sliding them up, once, on mount. Plain CSS
 * keyframes, so it costs no JavaScript at runtime; skipped entirely for
 * users who ask for reduced motion.
 */
export default function FadeUp({
  children,
  delay = 0,
  duration = 0.5,
  distance = 16,
  scale = 1,
  sx,
}: {
  children: React.ReactNode;
  /** Seconds before the animation starts. */
  delay?: number;
  /** Seconds the animation takes. */
  duration?: number;
  /** Pixels the content starts below its resting place. */
  distance?: number;
  /** Scale the content starts at. */
  scale?: number;
  sx?: SxProps<Theme>;
}) {
  return (
    <Box
      sx={[
        {
          animation: `${fadeUp(distance, scale)} ${duration}s cubic-bezier(0.22, 1, 0.36, 1) ${delay}s both`,
          "@media (prefers-reduced-motion: reduce)": { animation: "none" },
        },
        ...(Array.isArray(sx) ? sx : [sx]),
      ]}
    >
      {children}
    </Box>
  );
}
