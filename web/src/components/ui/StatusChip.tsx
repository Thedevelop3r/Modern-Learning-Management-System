import Chip from "@mui/material/Chip";
import { viz } from "@/theme/tokens";

type StatusTone = "good" | "warning" | "serious" | "critical" | "muted";

const STATUS_MAP: Record<string, { tone: StatusTone; label?: string }> = {
  active: { tone: "good" },
  provisioning: { tone: "warning" },
  pending: { tone: "warning" },
  pending_verification: { tone: "warning", label: "pending verification" },
  suspended: { tone: "critical" },
  failed: { tone: "critical" },
  misconfigured: { tone: "critical" },
  verified: { tone: "good" },
  graduated: { tone: "serious" },
  approved: { tone: "good" },
  rejected: { tone: "critical" },
  submitted: { tone: "serious" },
  under_review: { tone: "warning", label: "under review" },
  accepted: { tone: "good" },
  withdrawn: { tone: "muted" },
  paid: { tone: "good" },
  waived: { tone: "serious" },
};

const DARK_COLORS: Record<StatusTone, string> = {
  good: viz.status.good,
  warning: viz.status.warning,
  serious: viz.status.serious,
  critical: viz.status.critical,
  muted: "#9AA0B4",
};

const LIGHT_COLORS: Record<StatusTone, string> = {
  good: viz.statusLight.good,
  warning: viz.statusLight.warning,
  serious: viz.statusLight.serious,
  critical: viz.statusLight.critical,
  muted: viz.statusLight.muted,
};

/** Status never carries meaning by color alone — label ships beside it. */
export default function StatusChip({ status }: { status: string }) {
  const entry = STATUS_MAP[status] ?? { tone: "muted" as const };
  return (
    <Chip
      size="small"
      label={entry.label ?? status}
      sx={(theme) => {
        const color =
          theme.palette.mode === "light" ? LIGHT_COLORS[entry.tone] : DARK_COLORS[entry.tone];
        return {
          fontWeight: 600,
          textTransform: "capitalize",
          color,
          bgcolor: `${color}1f`,
          border: `1px solid ${color}40`,
        };
      }}
    />
  );
}
