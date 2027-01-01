"use client";

import { useQuery } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import SchoolOutlinedIcon from "@mui/icons-material/SchoolOutlined";
import EventAvailableOutlinedIcon from "@mui/icons-material/EventAvailableOutlined";
import ReceiptLongOutlinedIcon from "@mui/icons-material/ReceiptLongOutlined";
import CampaignOutlinedIcon from "@mui/icons-material/CampaignOutlined";
import ScheduleOutlinedIcon from "@mui/icons-material/ScheduleOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myDashboard } from "@/lib/api/dashboard";
import { myEnrollments } from "@/lib/api/enrollments";
import { myInvoices } from "@/lib/api/finance";

export default function StudentOverviewPage() {
  const { accessToken, me } = useAuth();

  const dashboardQuery = useQuery({
    queryKey: ["dashboard", accessToken],
    queryFn: () => myDashboard(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const enrollmentsQuery = useQuery({
    queryKey: ["my-enrollments", accessToken],
    queryFn: () => myEnrollments(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const invoicesQuery = useQuery({
    queryKey: ["my-invoices", accessToken],
    queryFn: () => myInvoices(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const dashboard = dashboardQuery.data;
  const activeEnrollments = (enrollmentsQuery.data ?? []).filter((e) => e.status === "enrolled");
  const unpaidInvoices = (invoicesQuery.data ?? []).filter(
    (inv) => inv.status !== "paid" && inv.status !== "waived",
  );
  const attendanceLabel =
    dashboard?.attendance_rate_30d != null ? `${Math.round(dashboard.attendance_rate_30d * 100)}%` : "—";

  const stats = [
    {
      label: "Active enrollments",
      value: enrollmentsQuery.isPending ? "…" : String(activeEnrollments.length),
      icon: <SchoolOutlinedIcon fontSize="small" />,
    },
    {
      label: "30-day attendance",
      value: dashboardQuery.isPending ? "…" : attendanceLabel,
      icon: <EventAvailableOutlinedIcon fontSize="small" />,
    },
    {
      label: "Unpaid invoices",
      value: invoicesQuery.isPending ? "…" : String(unpaidInvoices.length),
      icon: <ReceiptLongOutlinedIcon fontSize="small" />,
    },
    {
      label: "Unread announcements",
      value: dashboardQuery.isPending ? "…" : String(dashboard?.unread_announcements ?? 0),
      icon: <CampaignOutlinedIcon fontSize="small" />,
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          {me?.display_name ? `Welcome back, ${me.display_name}` : "Student overview"}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Your upcoming classes, enrollments, and recent activity.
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
        {dashboardQuery.isPending ? (
          <Box sx={{ display: "grid", placeItems: "center", py: 4 }}>
            <CircularProgress size={24} />
          </Box>
        ) : (dashboard?.upcoming_classes ?? []).length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No upcoming classes on your timetable.
          </Typography>
        ) : (
          <Stack spacing={1.5}>
            {(dashboard?.upcoming_classes ?? []).map((c) => (
              <Stack
                key={`${c.section_id}-${c.next_date}-${c.starts_at}`}
                direction="row"
                alignItems="center"
                justifyContent="space-between"
                sx={{ py: 0.75, borderBottom: "1px solid", borderColor: "divider" }}
              >
                <Stack>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {c.course_code} · {c.course_title}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    Section {c.section_code}
                    {c.location ? ` · ${c.location}` : ""}
                  </Typography>
                </Stack>
                <Chip
                  size="small"
                  icon={<ScheduleOutlinedIcon sx={{ fontSize: 14 }} />}
                  label={`${c.next_date} ${c.starts_at.slice(0, 5)}–${c.ends_at.slice(0, 5)}`}
                  variant="outlined"
                />
              </Stack>
            ))}
          </Stack>
        )}
      </GlassCard>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Current enrollments
        </Typography>
        {enrollmentsQuery.isPending ? (
          <Box sx={{ display: "grid", placeItems: "center", py: 4 }}>
            <CircularProgress size={24} />
          </Box>
        ) : activeEnrollments.length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            You are not enrolled in any sections yet.
          </Typography>
        ) : (
          <Stack spacing={1.5}>
            {activeEnrollments.map((e) => (
              <Stack
                key={e.id}
                direction="row"
                justifyContent="space-between"
                alignItems="center"
                sx={{ py: 0.75, borderBottom: "1px solid", borderColor: "divider" }}
              >
                <Stack>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {e.course_code} · {e.course_title}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    Section {e.section_code} · {e.term_name}
                  </Typography>
                </Stack>
                <StatusChip status={e.status} />
              </Stack>
            ))}
          </Stack>
        )}
      </GlassCard>
    </Stack>
  );
}
