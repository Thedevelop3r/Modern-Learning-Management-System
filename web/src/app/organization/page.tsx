import Grid from "@mui/material/Grid";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import GroupOutlinedIcon from "@mui/icons-material/GroupOutlined";
import BadgeOutlinedIcon from "@mui/icons-material/BadgeOutlined";
import PendingActionsOutlinedIcon from "@mui/icons-material/PendingActionsOutlined";
import AccountBalanceWalletOutlinedIcon from "@mui/icons-material/AccountBalanceWalletOutlined";
import StatTile from "@/components/ui/StatTile";
import GlassCard from "@/components/ui/GlassCard";
import StatusChip from "@/components/ui/StatusChip";
import { organizationMock } from "@/lib/mock-data";

const icons = [GroupOutlinedIcon, BadgeOutlinedIcon, PendingActionsOutlinedIcon, AccountBalanceWalletOutlinedIcon];

export default function OrganizationOverviewPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          High Physics School
        </Typography>
        <Typography variant="body2" color="text.secondary">
          hps.modernlms.test
        </Typography>
      </Stack>

      <Grid container spacing={2.5}>
        {organizationMock.stats.map((stat, i) => {
          const Icon = icons[i];
          return (
            <Grid key={stat.label} xs={12} sm={6} md={3}>
              <StatTile
                label={stat.label}
                value={stat.value}
                trend={stat.trend}
                icon={<Icon fontSize="small" />}
                delta={stat.delta ? { value: stat.delta, direction: stat.direction, goodDirection: "up" } : undefined}
              />
            </Grid>
          );
        })}
      </Grid>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Recently admitted students
        </Typography>
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell>Student</TableCell>
              <TableCell>Program</TableCell>
              <TableCell>Guardian</TableCell>
              <TableCell>Status</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {organizationMock.students.map((s) => (
              <TableRow key={s.name} hover>
                <TableCell>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {s.name}
                  </Typography>
                </TableCell>
                <TableCell>{s.program}</TableCell>
                <TableCell>{s.guardian}</TableCell>
                <TableCell>
                  <StatusChip status={s.status} />
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </GlassCard>
    </Stack>
  );
}
