import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import LinearProgress from "@mui/material/LinearProgress";
import SchoolOutlinedIcon from "@mui/icons-material/SchoolOutlined";
import EventAvailableOutlinedIcon from "@mui/icons-material/EventAvailableOutlined";
import AssignmentLateOutlinedIcon from "@mui/icons-material/AssignmentLateOutlined";
import CampaignOutlinedIcon from "@mui/icons-material/CampaignOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import { studentMock } from "@/lib/mock-data";

const icons = [SchoolOutlinedIcon, EventAvailableOutlinedIcon, AssignmentLateOutlinedIcon, CampaignOutlinedIcon];

export default function StudentOverviewPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Welcome back, Zoya
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Grade 5 · High Physics School
        </Typography>
      </Stack>

      <Grid container spacing={2.5}>
        {studentMock.stats.map((stat, i) => {
          const Icon = icons[i];
          return (
            <Grid key={stat.label} xs={12} sm={6} md={3}>
              <StatTile
                label={stat.label}
                value={stat.value}
                trend={stat.trend}
                icon={<Icon fontSize="small" />}
                delta={
                  stat.delta
                    ? { value: stat.delta, direction: stat.direction, goodDirection: stat.goodDirection ?? "up" }
                    : undefined
                }
              />
            </Grid>
          );
        })}
      </Grid>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Current enrollments
        </Typography>
        <Stack spacing={2.5}>
          {studentMock.enrollments.map((e) => (
            <Stack key={e.course} spacing={1}>
              <Stack direction="row" justifyContent="space-between" alignItems="baseline">
                <Stack>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {e.course}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    {e.teacher}
                  </Typography>
                </Stack>
                <Typography variant="body2" sx={{ fontWeight: 700 }} color="primary.main">
                  {e.grade}
                </Typography>
              </Stack>
              <LinearProgress
                variant="determinate"
                value={e.progress}
                sx={{
                  height: 6,
                  borderRadius: 999,
                  bgcolor: "action.hover",
                  "& .MuiLinearProgress-bar": { borderRadius: 999, background: "linear-gradient(90deg,#6366F1,#22D3EE)" },
                }}
              />
            </Stack>
          ))}
        </Stack>
      </GlassCard>
    </Stack>
  );
}
