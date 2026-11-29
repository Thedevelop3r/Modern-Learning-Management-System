import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import ApartmentOutlinedIcon from "@mui/icons-material/ApartmentOutlined";
import HourglassEmptyOutlinedIcon from "@mui/icons-material/HourglassEmptyOutlined";
import BlockOutlinedIcon from "@mui/icons-material/BlockOutlined";
import PaidOutlinedIcon from "@mui/icons-material/PaidOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import StatusChip from "@/components/ui/StatusChip";
import { provisionerMock } from "@/lib/mock-data";

const icons = [ApartmentOutlinedIcon, HourglassEmptyOutlinedIcon, BlockOutlinedIcon, PaidOutlinedIcon];

export default function ProvisionerOverviewPage() {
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
        {provisionerMock.stats.map((stat, i) => {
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
          Recent organizations
        </Typography>
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell>Organization</TableCell>
              <TableCell>Students</TableCell>
              <TableCell>Status</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {provisionerMock.organizations.map((org) => (
              <TableRow key={org.slug} hover>
                <TableCell>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {org.name}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    {org.slug}.modernlms.test
                  </Typography>
                </TableCell>
                <TableCell>{org.students.toLocaleString()}</TableCell>
                <TableCell>
                  <StatusChip status={org.status} />
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </GlassCard>
    </Stack>
  );
}
