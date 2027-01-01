"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import TextField from "@mui/material/TextField";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import OpenInNewOutlinedIcon from "@mui/icons-material/OpenInNewOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { listItemsPage, myLoans } from "@/lib/api/library";
import type { LibraryItem, Loan } from "@/lib/api/types";

const loanColumns: DataTableColumn<Loan>[] = [
  { key: "item", header: "Item", render: (l) => l.item_title },
  { key: "issued", header: "Issued", render: (l) => l.issued_at.slice(0, 10) },
  {
    key: "due",
    header: "Due",
    render: (l) => (
      <Stack direction="row" spacing={1} alignItems="center">
        <span>{l.due_at}</span>
        {l.overdue ? <Chip size="small" color="error" label="Overdue" /> : null}
      </Stack>
    ),
  },
  { key: "returned", header: "Returned", render: (l) => l.returned_at?.slice(0, 10) ?? "—" },
];

export default function StudentLibraryPage() {
  const { accessToken } = useAuth();
  const [q, setQ] = useState("");
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(25);

  const loansQuery = useQuery({
    queryKey: ["my-library-loans", accessToken],
    queryFn: () => myLoans(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const itemsQuery = useQuery({
    queryKey: ["library-items", accessToken, q, page, pageSize],
    queryFn: () =>
      listItemsPage(clientApiOrigin(), accessToken as string, {
        q: q || undefined,
        limit: pageSize,
        offset: page * pageSize,
      }),
    enabled: !!accessToken,
  });

  const catalogueColumns: DataTableColumn<LibraryItem>[] = [
    { key: "title", header: "Title", render: (i) => i.title },
    { key: "author", header: "Author", render: (i) => i.author ?? "—" },
    {
      key: "availability",
      header: "Availability",
      render: (i) =>
        i.kind === "book" ? (
          `${i.available_copies} / ${i.total_copies} available`
        ) : i.digital_url ? (
          <Button
            size="small"
            href={i.digital_url}
            target="_blank"
            rel="noopener noreferrer"
            startIcon={<OpenInNewOutlinedIcon />}
          >
            Open
          </Button>
        ) : (
          "—"
        ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Library
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Your current and past loans, and the school&apos;s catalogue.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          My loans
        </Typography>
        <DataTable
          columns={loanColumns}
          rows={loansQuery.data}
          rowKey={(l) => l.id}
          isLoading={loansQuery.isPending}
          error={loansQuery.error as Error | null}
          onRetry={() => loansQuery.refetch()}
          emptyMessage="You have no loans yet."
        />
      </GlassCard>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            Catalogue
          </Typography>
          <TextField
            size="small"
            placeholder="Search title or author"
            value={q}
            onChange={(e) => {
              setQ(e.target.value);
              setPage(0);
            }}
            sx={{ width: 240 }}
          />
        </Stack>
        <DataTable
          columns={catalogueColumns}
          rows={itemsQuery.data?.items}
          rowKey={(i) => i.id}
          isLoading={itemsQuery.isPending}
          isFetching={itemsQuery.isFetching && !itemsQuery.isPending}
          error={itemsQuery.error as Error | null}
          onRetry={() => itemsQuery.refetch()}
          emptyMessage="No catalogue items match this search."
          pagination={{
            mode: "offset",
            page,
            pageSize,
            total: itemsQuery.data?.total ?? 0,
            onPageChange: setPage,
            onPageSizeChange: (nextSize) => {
              setPageSize(nextSize);
              setPage(0);
            },
          }}
        />
      </GlassCard>
    </Stack>
  );
}
