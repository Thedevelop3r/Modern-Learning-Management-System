import Chip from "@mui/material/Chip";
import { viz } from "@/theme/tokens";

const STATUS_MAP: Record<string, { color: string; label?: string }> = {
  active: { color: viz.status.good },
  provisioning: { color: viz.status.warning },
  pending: { color: viz.status.warning },
  pending_verification: { color: viz.status.warning, label: "pending verification" },
  suspended: { color: viz.status.critical },
  failed: { color: viz.status.critical },
  misconfigured: { color: viz.status.critical },
  verified: { color: viz.status.good },
  graduated: { color: viz.status.serious },
  approved: { color: viz.status.good },
  rejected: { color: viz.status.critical },
  submitted: { color: viz.status.serious },
  under_review: { color: viz.status.warning, label: "under review" },
  accepted: { color: viz.status.good },
  withdrawn: { color: "#898781" },
  paid: { color: viz.status.good },
  waived: { color: viz.status.serious },
};

/** Status never carries meaning by color alone — label ships beside it. */
export default function StatusChip({ status }: { status: string }) {
  const entry = STATUS_MAP[status] ?? { color: "#898781" };
  return (
    <Chip
      size="small"
      label={entry.label ?? status}
      sx={{
        fontWeight: 600,
        textTransform: "capitalize",
        color: entry.color,
        bgcolor: `${entry.color}1f`,
        border: `1px solid ${entry.color}40`,
      }}
    />
  );
}
