"use client";

import { useId } from "react";
import { useTheme } from "@mui/material/styles";
import { viz } from "@/theme/tokens";

type SparklineProps = {
  points: number[];
  width?: number;
  height?: number;
  positive?: boolean;
};

/**
 * Minimal trend sparkline for stat tiles:
 * 2px line, round joins, a ~10% opacity area wash, current-period accent.
 * Not a full chart — no axes/gridlines/tooltip, by design.
 */
export default function Sparkline({ points, width = 96, height = 32, positive = true }: SparklineProps) {
  const theme = useTheme();
  const mode = theme.palette.mode;
  const gradientId = useId();

  if (points.length < 2) return null;

  const min = Math.min(...points);
  const max = Math.max(...points);
  const range = max - min || 1;
  const stepX = width / (points.length - 1);

  const coords = points.map((p, i) => {
    const x = i * stepX;
    const y = height - ((p - min) / range) * (height - 4) - 2;
    return [x, y] as const;
  });

  const linePath = coords.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x},${y}`).join(" ");
  const areaPath = `${linePath} L${width},${height} L0,${height} Z`;

  const color = positive
    ? viz.status.good
    : mode === "dark"
      ? viz.categorical.dark[7]
      : viz.categorical.light[7];

  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-hidden>
      <defs>
        <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity={0.22} />
          <stop offset="100%" stopColor={color} stopOpacity={0} />
        </linearGradient>
      </defs>
      <path d={areaPath} fill={`url(#${gradientId})`} stroke="none" />
      <path
        d={linePath}
        fill="none"
        stroke={color}
        strokeWidth={2}
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx={coords[coords.length - 1][0]} cy={coords[coords.length - 1][1]} r={3} fill={color} />
    </svg>
  );
}
