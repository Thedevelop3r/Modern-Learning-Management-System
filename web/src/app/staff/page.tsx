import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Chip from "@mui/material/Chip";
import ClassOutlinedIcon from "@mui/icons-material/ClassOutlined";
import GroupsOutlinedIcon from "@mui/icons-material/GroupsOutlined";
import PendingActionsOutlinedIcon from "@mui/icons-material/PendingActionsOutlined";
import InsightsOutlinedIcon from "@mui/icons-material/InsightsOutlined";
import ScheduleOutlinedIcon from "@mui/icons-material/ScheduleOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import { staffMock } from "@/lib/mock-data";

const icons = [ClassOutlinedIcon, GroupsOutlinedIcon, PendingActionsOutlinedIcon, InsightsOutlinedIcon];

export default function StaffOverviewPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Good morning, Mr. Siddiqui
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Physics department · High Physics School
        </Typography>
      </Stack>

      <Grid container spacing={2.5}>
        {staffMock.stats.map((stat, i) => {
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
          Your classes
        </Typography>
        <Grid container spacing={2}>
          {staffMock.classes.map((c) => (
            <Grid key={c.name} xs={12} sm={6} md={4}>
              <GlassCard hoverLift sx={{ p: 2.25 }}>
                <Stack spacing={1.25}>
                  <Typography variant="body2" sx={{ fontWeight: 700 }}>
                    {c.name}
                  </Typography>
                  <Stack direction="row" spacing={1} flexWrap="wrap">
                    <Chip
                      size="small"
                      icon={<GroupsOutlinedIcon sx={{ fontSize: 14 }} />}
                      label={`${c.students} students`}
                      variant="outlined"
                    />
                    <Chip
                      size="small"
                      icon={<ScheduleOutlinedIcon sx={{ fontSize: 14 }} />}
                      label={c.nextSession}
                      variant="outlined"
                    />
                  </Stack>
                </Stack>
              </GlassCard>
            </Grid>
          ))}
        </Grid>
      </GlassCard>
    </Stack>
  );
}
