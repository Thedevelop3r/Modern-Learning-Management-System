"use client";

import { useQuery } from "@tanstack/react-query";
import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { analyticsByCampus, analyticsSummary } from "@/lib/api/analytics";
import type { CampusAnalytics } from "@/lib/api/types";

function percent(value: number | null): string {
  return value === null ? "—" : `${Math.round(value * 100)}%`;
}

function StatCard({ label, value }: { label: string; value: string }) {
  return (
    <GlassCard sx={{ p: 2 }}>
      <Typography variant="caption" color="text.secondary">
        {label}
      </Typography>
      <Typography variant="h5" sx={{ fontWeight: 700 }}>
        {value}
      </Typography>
    </GlassCard>
  );
}

const campusColumns: DataTableColumn<CampusAnalytics>[] = [
  { key: "campus", header: "Campus", render: (c) => c.campus_name ?? "Unassigned" },
  { key: "students", header: "Students", render: (c) => c.active_students },
  { key: "staff", header: "Staff", render: (c) => c.active_staff },
  { key: "sections", header: "Sections", render: (c) => c.active_sections },
  { key: "avg_size", header: "Avg. section size", render: (c) => c.avg_section_size?.toFixed(1) ?? "—" },
  { key: "attendance", header: "Attendance (30d)", render: (c) => percent(c.attendance_rate_30d) },
  { key: "fees", header: "Fee collection", render: (c) => percent(c.fee_collection_rate) },
  { key: "leave", header: "Pending leave", render: (c) => c.pending_leave_requests },
];

export default function OrganizationAnalyticsPage() {
  const { accessToken } = useAuth();

  const summaryQuery = useQuery({
    queryKey: ["analytics-summary", accessToken],
    queryFn: () => analyticsSummary(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const byCampusQuery = useQuery({
    queryKey: ["analytics-by-campus", accessToken],
    queryFn: () => analyticsByCampus(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const summary = summaryQuery.data;

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Analytics
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Organisation-wide numbers, and the same breakdown per campus.
        </Typography>
      </Stack>

      {summary ? (
        <Grid container spacing={2}>
          <Grid xs={6} sm={3}>
            <StatCard label="Active students" value={String(summary.active_students)} />
          </Grid>
          <Grid xs={6} sm={3}>
            <StatCard label="Active staff" value={String(summary.active_staff)} />
          </Grid>
          <Grid xs={6} sm={3}>
            <StatCard label="Avg. section size" value={summary.avg_section_size?.toFixed(1) ?? "—"} />
          </Grid>
          <Grid xs={6} sm={3}>
            <StatCard label="Attendance (30d)" value={percent(summary.attendance_rate_30d)} />
          </Grid>
          <Grid xs={6} sm={3}>
            <StatCard label="Fee collection" value={percent(summary.fee_collection_rate)} />
          </Grid>
          <Grid xs={6} sm={3}>
            <StatCard label="Pending leave requests" value={String(summary.pending_leave_requests)} />
          </Grid>
        </Grid>
      ) : null}

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          By campus
        </Typography>
        <DataTable
          columns={campusColumns}
          rows={byCampusQuery.data}
          rowKey={(c) => c.campus_id ?? "unassigned"}
          isLoading={byCampusQuery.isPending}
          error={byCampusQuery.error as Error | null}
          onRetry={() => byCampusQuery.refetch()}
          emptyMessage="No campuses recorded yet."
        />
      </GlassCard>
    </Stack>
  );
}
