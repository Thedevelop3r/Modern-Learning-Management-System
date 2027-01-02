"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import TextField from "@mui/material/TextField";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import OpenInNewOutlinedIcon from "@mui/icons-material/OpenInNewOutlined";
import AutorenewOutlinedIcon from "@mui/icons-material/AutorenewOutlined";
import BookmarkAddOutlinedIcon from "@mui/icons-material/BookmarkAddOutlined";
import CancelOutlinedIcon from "@mui/icons-material/CancelOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  cancelReservation,
  listItemsPage,
  myLoans,
  myReservations,
  renewMyLoan,
  reserveItem,
  type LibraryReservation,
} from "@/lib/api/library";
import type { LibraryItem, Loan } from "@/lib/api/types";

export default function StudentLibraryPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [q, setQ] = useState("");
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(25);

  const loansQuery = useQuery({
    queryKey: ["my-library-loans", accessToken],
    queryFn: () => myLoans(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const reservationsQuery = useQuery({
    queryKey: ["my-library-reservations", accessToken],
    queryFn: () => myReservations(clientApiOrigin(), accessToken as string),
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

  const renewMutation = useMutation({
    mutationFn: (loanId: string) => renewMyLoan(clientApiOrigin(), accessToken as string, loanId),
    onSuccess: (loan) => {
      showToast(`Loan renewed — new due date is ${loan.due_at}.`, "success");
      queryClient.invalidateQueries({ queryKey: ["my-library-loans"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not renew this loan.", "error");
    },
  });

  const reserveMutation = useMutation({
    mutationFn: (itemId: string) => reserveItem(clientApiOrigin(), accessToken as string, itemId),
    onSuccess: (res) => {
      showToast(`Reservation placed for "${res.item_title}".`, "success");
      queryClient.invalidateQueries({ queryKey: ["my-library-reservations"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not reserve this book.", "error");
    },
  });

  const cancelMutation = useMutation({
    mutationFn: (reservationId: string) =>
      cancelReservation(clientApiOrigin(), accessToken as string, reservationId),
    onSuccess: () => {
      showToast("Reservation cancelled.", "info");
      queryClient.invalidateQueries({ queryKey: ["my-library-reservations"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not cancel reservation.", "error");
    },
  });

  const activeReservedItemIds = new Set(
    (reservationsQuery.data ?? []).filter((r) => r.status === "active").map((r) => r.item_id),
  );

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
    {
      key: "actions",
      header: "",
      align: "right",
      render: (l) =>
        !l.returned_at && !l.overdue ? (
          <Button
            size="small"
            variant="outlined"
            startIcon={<AutorenewOutlinedIcon />}
            disabled={renewMutation.isPending}
            onClick={() => renewMutation.mutate(l.id)}
          >
            Renew (+7d)
          </Button>
        ) : null,
    },
  ];

  const reservationColumns: DataTableColumn<LibraryReservation>[] = [
    { key: "item", header: "Book", render: (r) => r.item_title },
    { key: "placed", header: "Placed", render: (r) => r.created_at.slice(0, 10) },
    { key: "status", header: "Status", render: (r) => <StatusChip status={r.status} /> },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (r) =>
        r.status === "active" ? (
          <Button
            size="small"
            color="error"
            startIcon={<CancelOutlinedIcon />}
            disabled={cancelMutation.isPending}
            onClick={() => cancelMutation.mutate(r.id)}
          >
            Cancel
          </Button>
        ) : null,
    },
  ];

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
    {
      key: "reserve",
      header: "",
      align: "right",
      render: (i) =>
        i.kind === "book" && i.available_copies === 0 ? (
          activeReservedItemIds.has(i.id) ? (
            <Chip size="small" color="info" variant="outlined" label="Reserved" />
          ) : (
            <Button
              size="small"
              variant="outlined"
              startIcon={<BookmarkAddOutlinedIcon />}
              disabled={reserveMutation.isPending}
              onClick={() => reserveMutation.mutate(i.id)}
            >
              Reserve
            </Button>
          )
        ) : null,
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Library
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Renew active loans, reserve checked-out books, and browse the school&apos;s catalogue.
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
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          My reservations
        </Typography>
        <DataTable
          columns={reservationColumns}
          rows={reservationsQuery.data}
          rowKey={(r) => r.id}
          isLoading={reservationsQuery.isPending}
          error={reservationsQuery.error as Error | null}
          onRetry={() => reservationsQuery.refetch()}
          emptyMessage="You have no book reservations."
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
          />
        </Stack>
        <DataTable
          columns={catalogueColumns}
          rows={itemsQuery.data?.items}
          rowKey={(i) => i.id}
          isLoading={itemsQuery.isPending}
          error={itemsQuery.error as Error | null}
          onRetry={() => itemsQuery.refetch()}
          emptyMessage="No matching items."
          pagination={{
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
