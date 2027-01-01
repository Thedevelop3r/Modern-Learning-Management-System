"use client";

import { useQuery } from "@tanstack/react-query";
import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Box from "@mui/material/Box";
import ClassOutlinedIcon from "@mui/icons-material/ClassOutlined";
import PendingActionsOutlinedIcon from "@mui/icons-material/PendingActionsOutlined";
import CampaignOutlinedIcon from "@mui/icons-material/CampaignOutlined";
import NotificationsActiveOutlinedIcon from "@mui/icons-material/NotificationsActiveOutlined";
import ScheduleOutlinedIcon from "@mui/icons-material/ScheduleOutlined";
import RoomOutlinedIcon from "@mui/icons-material/RoomOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myDashboard } from "@/lib/api/dashboard";

export default function StaffOverviewPage() {
  const { accessToken, me } = useAuth();

  const dashboardQuery = useQuery({
    queryKey: ["dashboard", accessToken],
    queryFn: () => myDashboard(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const data = dashboardQuery.data;
  const loading = dashboardQuery.isPending;
  const pendingTotal = (data?.pending_grading ?? []).reduce((sum, item) => sum + item.pending, 0);

  const stats = [
    {
      label: "Upcoming classes",
      value: loading ? "…" : String(data?.upcoming_classes.length ?? 0),
      icon: <ClassOutlinedIcon fontSize="small" />,
    },
    {
      label: "Pending grading",
      value: loading ? "…" : String(pendingTotal),
      icon: <PendingActionsOutlinedIcon fontSize="small" />,
    },
    {
      label: "Unread announcements",
      value: loading ? "…" : String(data?.unread_announcements ?? 0),
      icon: <CampaignOutlinedIcon fontSize="small" />,
    },
    {
      label: "Unread notifications",
      value: loading ? "…" : String(data?.unread_notifications ?? 0),
      icon: <NotificationsActiveOutlinedIcon fontSize="small" />,
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          {me?.display_name ? `Welcome back, ${me.display_name}` : "Teacher overview"}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Your upcoming classes and submissions waiting to be graded.
        </Typography>
      </Stack>

      <Grid container spacing={2.5}>
        {stats.map((stat) => (
          <Grid key={stat.label} xs={12} sm={6} md={3}>
            <StatTile label={stat.label} value={stat.value} icon={stat.icon} />
          </Grid>
        ))}
      </Grid>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Upcoming classes
        </Typography>
        {loading ? (
          <Box sx={{ display: "grid", placeItems: "center", py: 4 }}>
            <CircularProgress size={24} />
          </Box>
        ) : (data?.upcoming_classes ?? []).length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No upcoming classes scheduled.
          </Typography>
        ) : (
          <Grid container spacing={2}>
            {(data?.upcoming_classes ?? []).map((c) => (
              <Grid key={`${c.section_id}-${c.next_date}-${c.starts_at}`} xs={12} sm={6} md={4}>
                <GlassCard hoverLift sx={{ p: 2.25 }}>
                  <Stack spacing={1.25}>
                    <Typography variant="body2" sx={{ fontWeight: 700 }}>
                      {c.course_code} · {c.course_title} ({c.section_code})
                    </Typography>
                    <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
                      <Chip
                        size="small"
                        icon={<ScheduleOutlinedIcon sx={{ fontSize: 14 }} />}
                        label={`${c.next_date} ${c.starts_at.slice(0, 5)}–${c.ends_at.slice(0, 5)}`}
                        variant="outlined"
                      />
                      {c.location ? (
                        <Chip
                          size="small"
                          icon={<RoomOutlinedIcon sx={{ fontSize: 14 }} />}
                          label={c.location}
                          variant="outlined"
                        />
                      ) : null}
                    </Stack>
                  </Stack>
                </GlassCard>
              </Grid>
            ))}
          </Grid>
        )}
      </GlassCard>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Waiting to be graded
        </Typography>
        {loading ? (
          <Box sx={{ display: "grid", placeItems: "center", py: 4 }}>
            <CircularProgress size={24} />
          </Box>
        ) : (data?.pending_grading ?? []).length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            All caught up — no ungraded submissions.
          </Typography>
        ) : (
          <Stack spacing={1.5}>
            {(data?.pending_grading ?? []).map((item) => (
              <Stack
                key={item.assignment_id}
                direction="row"
                alignItems="center"
                justifyContent="space-between"
                sx={{ py: 0.75, borderBottom: "1px solid", borderColor: "divider" }}
              >
                <Stack>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {item.title}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    {item.course_code} · Section {item.section_code}
                  </Typography>
                </Stack>
                <Chip size="small" color="warning" label={`${item.pending} pending`} />
              </Stack>
            ))}
          </Stack>
        )}
      </GlassCard>
    </Stack>
  );
}
