import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Chip from "@mui/material/Chip";
import ConstructionOutlinedIcon from "@mui/icons-material/ConstructionOutlined";
import GlassCard from "./GlassCard";

/**
 * Placeholder for a nav item not yet wired to the backend (see
 * PROGRESS.md) — keeps every nav link clickable instead of a 404,
 * and names the exact backend dependency so the gap is visible, not silent.
 */
export default function ComingSoon({
  title,
  note,
  phase = 2,
}: {
  title: string;
  note: string;
  /** Which PROGRESS.md phase this is tracked under — defaults to the Phase 2 backlog. */
  phase?: 1 | 2;
}) {
  return (
    <GlassCard sx={{ p: 5, textAlign: "center", maxWidth: 560, mx: "auto", mt: { xs: 2, md: 6 } }}>
      <Stack spacing={2} alignItems="center">
        <Stack
          sx={{
            width: 56,
            height: 56,
            borderRadius: "50%",
            display: "grid",
            placeItems: "center",
            background: "linear-gradient(135deg, rgba(99,102,241,0.18), rgba(34,211,238,0.18))",
          }}
        >
          <ConstructionOutlinedIcon sx={{ color: "primary.main" }} />
        </Stack>
        <Typography variant="h6" sx={{ fontWeight: 700 }}>
          {title}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {note}
        </Typography>
        <Chip label={`Phase ${phase} — tracked in PROGRESS.md`} size="small" variant="outlined" />
      </Stack>
    </GlassCard>
  );
}
