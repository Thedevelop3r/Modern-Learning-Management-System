"use client";

import { useQuery } from "@tanstack/react-query";
import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import ApartmentOutlinedIcon from "@mui/icons-material/ApartmentOutlined";
import HourglassEmptyOutlinedIcon from "@mui/icons-material/HourglassEmptyOutlined";
import BlockOutlinedIcon from "@mui/icons-material/BlockOutlined";
import PublicOutlinedIcon from "@mui/icons-material/PublicOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { usePlatformAuth } from "@/lib/auth/PlatformAuthContext";
import { platformApiOrigin } from "@/lib/platformApi";
import { listOrganizations } from "@/lib/api/platformOrganizations";
import type { PlatformOrganizationSummary } from "@/lib/api/types";

const orgColumns: DataTableColumn<PlatformOrganizationSummary>[] = [
  {
    key: "name",
    header: "Organization",
    render: (org) => (
      <Stack>
        <Typography variant="body2" sx={{ fontWeight: 600 }}>
          {org.name}
        </Typography>
        <Typography variant="caption" color="text.secondary">
          {org.slug}
        </Typography>
      </Stack>
    ),
  },
  { key: "kind", header: "Kind", render: (org) => org.kind },
  { key: "region", header: "Region", render: (org) => org.region ?? "—" },
  { key: "status", header: "Status", render: (org) => <StatusChip status={org.status} /> },
];

export default function ProvisionerOverviewPage() {
  const { accessToken } = usePlatformAuth();

  const orgsQuery = useQuery({
    queryKey: ["platform-organizations-overview", accessToken],
    queryFn: () => listOrganizations(platformApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const orgs = orgsQuery.data ?? [];
  const loading = orgsQuery.isPending;

  const activeCount = orgs.filter((o) => o.status === "active").length;
  const pendingCount = orgs.filter(
    (o) => o.status === "pending_verification" || o.status === "provisioning",
  ).length;
  const suspendedCount = orgs.filter((o) => o.status === "suspended").length;

  const stats = [
    {
      label: "Active organizations",
      value: loading ? "…" : activeCount.toLocaleString(),
      icon: <ApartmentOutlinedIcon fontSize="small" />,
    },
    {
      label: "Pending verification",
      value: loading ? "…" : pendingCount.toLocaleString(),
      icon: <HourglassEmptyOutlinedIcon fontSize="small" />,
    },
    {
      label: "Suspended tenants",
      value: loading ? "…" : suspendedCount.toLocaleString(),
      icon: <BlockOutlinedIcon fontSize="small" />,
    },
    {
      label: "Total organizations",
      value: loading ? "…" : orgs.length.toLocaleString(),
      icon: <PublicOutlinedIcon fontSize="small" />,
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Platform overview
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Every tenant on Modern LMS, at a glance.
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
          Recent organizations
        </Typography>
        <DataTable
          columns={orgColumns}
          rows={orgs.slice(0, 10)}
          rowKey={(o) => o.id}
          isLoading={orgsQuery.isPending}
          error={orgsQuery.error as Error | null}
          onRetry={() => orgsQuery.refetch()}
          emptyMessage="No organizations provisioned yet."
        />
      </GlassCard>
    </Stack>
  );
}
