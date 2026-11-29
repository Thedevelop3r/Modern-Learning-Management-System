"use client";

import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Box from "@mui/material/Box";
import Chip from "@mui/material/Chip";
import GlassCard from "@/components/ui/GlassCard";
import StatTile from "@/components/ui/StatTile";
import { usePlatformAuth } from "@/lib/auth/PlatformAuthContext";
import { platformApiOrigin } from "@/lib/platformApi";
import { getMigrationsStatus } from "@/lib/api/platformMigrations";

export default function ProvisionerMigrationsPage() {
  const { accessToken } = usePlatformAuth();

  const dashboardQuery = useQuery({
    queryKey: ["platform-migrations", accessToken],
    queryFn: () => getMigrationsStatus(platformApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const dashboard = dashboardQuery.data;

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Migrations
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Whether the control database and every tenant database are up to date.
        </Typography>
      </Stack>

      {dashboardQuery.isPending ? (
        <GlassCard sx={{ p: 3 }}>
          <Typography variant="body2" color="text.secondary">
            Loading…
          </Typography>
        </GlassCard>
      ) : dashboardQuery.error || !dashboard ? (
        <GlassCard sx={{ p: 3 }}>
          <Typography variant="body2" color="error">
            Could not load the migrations dashboard.
          </Typography>
        </GlassCard>
      ) : (
        <Stack spacing={3}>
          <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
            <Stack spacing={1.5}>
              <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                Control database
              </Typography>
              <Stack direction="row" spacing={1.5} alignItems="center">
                <Chip
                  size="small"
                  color={dashboard.control.pending.length === 0 ? "success" : "warning"}
                  label={
                    dashboard.control.pending.length === 0
                      ? "Up to date"
                      : `${dashboard.control.pending.length} pending`
                  }
                />
                <Typography variant="body2" color="text.secondary">
                  {dashboard.control.applied_count} / {dashboard.control.known_count} migrations applied
                </Typography>
              </Stack>
              {dashboard.control.pending.length > 0 ? (
                <Stack spacing={0.5}>
                  {dashboard.control.pending.map((m) => (
                    <Typography key={m.version} variant="caption" color="text.secondary">
                      v{m.version} — {m.description}
                    </Typography>
                  ))}
                </Stack>
              ) : null}
            </Stack>
          </GlassCard>

          <Stack direction="row" spacing={2} flexWrap="wrap" useFlexGap>
            <Box sx={{ minWidth: 160 }}>
              <StatTile label="Tenants checked" value={dashboard.tenants_checked.toLocaleString()} />
            </Box>
            <Box sx={{ minWidth: 160 }}>
              <StatTile label="Tenants behind" value={dashboard.tenants_behind.length.toLocaleString()} />
            </Box>
            <Box sx={{ minWidth: 160 }}>
              <StatTile label="Unreachable" value={dashboard.tenants_unreachable.toLocaleString()} />
            </Box>
            <Box sx={{ minWidth: 160 }}>
              <StatTile label="Not provisioned" value={dashboard.tenants_not_provisioned.toLocaleString()} />
            </Box>
          </Stack>

          <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
            <Stack spacing={1.5}>
              <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                Tenants behind
              </Typography>
              {dashboard.tenants_behind.length === 0 ? (
                <Typography variant="body2" color="text.secondary">
                  No tenant databases are missing a migration.
                </Typography>
              ) : (
                dashboard.tenants_behind.map((t) => (
                  <Stack key={t.organization_id} direction="row" justifyContent="space-between">
                    <Typography variant="body2">{t.name}</Typography>
                    <Typography variant="caption" color="text.secondary">
                      {t.pending_count} pending
                    </Typography>
                  </Stack>
                ))
              )}
              {dashboard.oldest_check ? (
                <Typography variant="caption" color="text.secondary">
                  Oldest check: {new Date(dashboard.oldest_check).toLocaleString()}
                </Typography>
              ) : null}
            </Stack>
          </GlassCard>
        </Stack>
      )}
    </Stack>
  );
}
