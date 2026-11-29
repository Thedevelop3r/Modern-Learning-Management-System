"use client";

import Box from "@mui/material/Box";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import TrendingUpIcon from "@mui/icons-material/TrendingUp";
import TrendingDownIcon from "@mui/icons-material/TrendingDown";
import GlassCard from "./GlassCard";
import Sparkline from "./Sparkline";
import { viz } from "@/theme/tokens";

export type StatTileProps = {
  label: string;
  value: string;
  delta?: { value: string; goodDirection: "up" | "down"; direction: "up" | "down" };
  trend?: number[];
  icon?: React.ReactNode;
};

/** Stat tile: label, compact value, optional signed delta, optional sparkline. */
export default function StatTile({ label, value, delta, trend, icon }: StatTileProps) {
  const deltaIsGood = delta ? delta.direction === delta.goodDirection : true;
  const deltaColor = delta ? (deltaIsGood ? viz.status.good : viz.status.critical) : undefined;

  return (
    <GlassCard hoverLift sx={{ p: 2.5, height: "100%" }}>
      <Stack direction="row" alignItems="flex-start" justifyContent="space-between" spacing={1}>
        <Stack spacing={0.75} sx={{ minWidth: 0 }}>
          <Typography variant="body2" color="text.secondary" noWrap>
            {label}
          </Typography>
          <Typography variant="h4" sx={{ fontSize: 28, lineHeight: 1.1 }}>
            {value}
          </Typography>
          {delta && (
            <Stack direction="row" alignItems="center" spacing={0.5}>
              {delta.direction === "up" ? (
                <TrendingUpIcon sx={{ fontSize: 16, color: deltaColor }} />
              ) : (
                <TrendingDownIcon sx={{ fontSize: 16, color: deltaColor }} />
              )}
              <Typography variant="caption" sx={{ color: deltaColor, fontWeight: 600 }}>
                {delta.value}
              </Typography>
              <Typography variant="caption" color="text.secondary">
                vs last period
              </Typography>
            </Stack>
          )}
        </Stack>
        {icon && (
          <Box
            sx={(theme) => ({
              display: "grid",
              placeItems: "center",
              width: 40,
              height: 40,
              borderRadius: 2,
              flexShrink: 0,
              color: theme.palette.primary.main,
              background:
                theme.palette.mode === "dark" ? "rgba(99,102,241,0.14)" : "rgba(99,102,241,0.1)",
            })}
          >
            {icon}
          </Box>
        )}
      </Stack>
      {trend && trend.length > 1 && (
        <Box sx={{ mt: 1.5 }}>
          <Sparkline points={trend} positive={deltaIsGood} />
        </Box>
      )}
    </GlassCard>
  );
}
