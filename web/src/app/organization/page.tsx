"use client";

import { useQuery } from "@tanstack/react-query";
import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import GroupOutlinedIcon from "@mui/icons-material/GroupOutlined";
import BadgeOutlinedIcon from "@mui/icons-material/BadgeOutlined";
import ClassOutlinedIcon from "@mui/icons-material/ClassOutlined";
import NotificationsActiveOutlinedIcon from "@mui/icons-material/NotificationsActiveOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import OnboardingChecklist from "@/components/organization/OnboardingChecklist";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin, currentTenantSlug } from "@/lib/api/clientOrigin";
import { myDashboard } from "@/lib/api/dashboard";
import { listStudentsPage } from "@/lib/api/students";
import type { Student } from "@/lib/api/types";

const studentColumns: DataTableColumn<Student>[] = [
  {
    key: "name",
    header: "Student",
    render: (s) => (
      <Typography variant="body2" sx={{ fontWeight: 600 }}>
        {s.display_name}
      </Typography>
    ),
  },
  { key: "student_id", header: "Student ID", render: (s) => s.student_id },
  { key: "email", header: "Email", render: (s) => s.email ?? "—" },
  { key: "status", header: "Status", render: (s) => <StatusChip status={s.status} /> },
];

export default function OrganizationOverviewPage() {
  const { accessToken, me } = useAuth();
  const slug = currentTenantSlug();

  const dashboardQuery = useQuery({
    queryKey: ["dashboard", accessToken],
    queryFn: () => myDashboard(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const studentsQuery = useQuery({
    queryKey: ["students-recent", accessToken],
    queryFn: () => listStudentsPage(clientApiOrigin(), accessToken as string, { limit: 10, offset: 0 }),
    enabled: !!accessToken,
  });

  const org = dashboardQuery.data?.organisation;
  const loading = dashboardQuery.isPending;

  const stats = [
    {
      label: "Active students",
      value: loading ? "…" : (org?.active_students ?? studentsQuery.data?.total ?? 0).toLocaleString(),
      icon: <GroupOutlinedIcon fontSize="small" />,
    },
    {
      label: "Active staff",
      value: loading ? "…" : (org?.active_staff ?? 0).toLocaleString(),
      icon: <BadgeOutlinedIcon fontSize="small" />,
    },
    {
      label: "Active sections",
      value: loading ? "…" : (org?.sections ?? 0).toLocaleString(),
      icon: <ClassOutlinedIcon fontSize="small" />,
    },
    {
      label: "Unread notifications",
      value: loading ? "…" : (dashboardQuery.data?.unread_notifications ?? 0).toLocaleString(),
      icon: <NotificationsActiveOutlinedIcon fontSize="small" />,
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          {me?.display_name ? `Welcome back, ${me.display_name}` : "Organization overview"}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {slug ? `Workspace · ${slug}` : "Live figures from your organization."}
        </Typography>
      </Stack>

      <Grid container spacing={2.5}>
        {stats.map((stat) => (
          <Grid key={stat.label} xs={12} sm={6} md={3}>
            <StatTile label={stat.label} value={stat.value} icon={stat.icon} />
          </Grid>
        ))}
      </Grid>

      <OnboardingChecklist
        activeStudents={org?.active_students ?? studentsQuery.data?.total ?? 0}
        activeStaff={org?.active_staff ?? 0}
        sections={org?.sections ?? 0}
        dashboardLoading={loading}
      />

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Recently admitted students
        </Typography>
        <DataTable
          columns={studentColumns}
          rows={studentsQuery.data?.items}
          rowKey={(s) => s.user_id}
          isLoading={studentsQuery.isPending}
          error={studentsQuery.error as Error | null}
          onRetry={() => studentsQuery.refetch()}
          emptyMessage="No students admitted yet."
        />
      </GlassCard>
    </Stack>
  );
}
