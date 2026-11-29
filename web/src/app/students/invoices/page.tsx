"use client";

import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Chip from "@mui/material/Chip";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myInvoices } from "@/lib/api/finance";
import type { Invoice } from "@/lib/api/types";

const columns: DataTableColumn<Invoice>[] = [
  { key: "description", header: "Description", render: (i) => i.description },
  { key: "amount", header: "Amount", render: (i) => i.amount.toFixed(2) },
  {
    key: "due",
    header: "Due",
    render: (i) => (
      <Stack direction="row" spacing={1} alignItems="center">
        <span>{i.due_on}</span>
        {i.overdue ? <Chip size="small" color="error" label="Overdue" /> : null}
      </Stack>
    ),
  },
  { key: "status", header: "Status", render: (i) => <StatusChip status={i.status} /> },
];

export default function StudentInvoicesPage() {
  const { accessToken } = useAuth();

  const invoicesQuery = useQuery({
    queryKey: ["my-invoices", accessToken],
    queryFn: () => myInvoices(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Invoices
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Your fees, newest first.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={invoicesQuery.data}
          rowKey={(i) => i.id}
          isLoading={invoicesQuery.isPending}
          error={invoicesQuery.error as Error | null}
          onRetry={() => invoicesQuery.refetch()}
          emptyMessage="No invoices yet."
        />
      </GlassCard>
    </Stack>
  );
}
