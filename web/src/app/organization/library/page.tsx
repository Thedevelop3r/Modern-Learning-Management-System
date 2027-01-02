"use client";

import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import IconButton from "@mui/material/IconButton";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import FormControlLabel from "@mui/material/FormControlLabel";
import Switch from "@mui/material/Switch";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Chip from "@mui/material/Chip";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import AssignmentReturnOutlinedIcon from "@mui/icons-material/AssignmentReturnOutlined";
import SearchOutlinedIcon from "@mui/icons-material/SearchOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  createItem,
  deleteItem,
  getLibraryFineSettings,
  issueItem,
  listItemsPage,
  listLoansPage,
  lookupIsbn,
  returnLoan,
  updateLibraryFineSettings,
} from "@/lib/api/library";
import { listStudents } from "@/lib/api/students";
import { ApiError } from "@/lib/api/http";
import type { LibraryItem, LibraryItemKind, Loan } from "@/lib/api/types";

function IssueDialog({ item, onClose }: { item: LibraryItem; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [studentUserId, setStudentUserId] = useState("");
  const [dueAt, setDueAt] = useState("");

  const studentsQuery = useQuery({
    queryKey: ["students", accessToken],
    queryFn: () => listStudents(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const issueMutation = useMutation({
    mutationFn: () =>
      issueItem(clientApiOrigin(), accessToken as string, item.id, {
        student_user_id: studentUserId,
        due_at: dueAt || undefined,
      }),
    onSuccess: () => {
      showToast(`${item.title} issued.`, "success");
      queryClient.invalidateQueries({ queryKey: ["library-items"] });
      queryClient.invalidateQueries({ queryKey: ["library-loans"] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not issue this item.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Issue &quot;{item.title}&quot;</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField
            select
            label="Student"
            size="small"
            value={studentUserId}
            onChange={(e) => setStudentUserId(e.target.value)}
            disabled={studentsQuery.isPending}
          >
            {(studentsQuery.data ?? []).map((student) => (
              <MenuItem key={student.user_id} value={student.user_id}>
                {student.display_name} ({student.student_id})
              </MenuItem>
            ))}
          </TextField>
          <TextField
            label="Due date"
            type="date"
            value={dueAt}
            onChange={(e) => setDueAt(e.target.value)}
            InputLabelProps={{ shrink: true }}
            helperText="Leave blank for 14 days from today."
            fullWidth
            size="small"
          />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          disabled={!studentUserId || issueMutation.isPending}
          onClick={() => issueMutation.mutate()}
        >
          Issue
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function CatalogueSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [issueFor, setIssueFor] = useState<LibraryItem | null>(null);
  const [form, setForm] = useState({
    title: "",
    author: "",
    isbn: "",
    kind: "book" as LibraryItemKind,
    totalCopies: "1",
    digitalUrl: "",
  });

  const [q, setQ] = useState("");
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(25);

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

  const createMutation = useMutation({
    mutationFn: () =>
      createItem(clientApiOrigin(), accessToken as string, {
        title: form.title,
        author: form.author || undefined,
        isbn: form.isbn || undefined,
        kind: form.kind,
        total_copies: form.kind === "book" ? Number(form.totalCopies) : undefined,
        digital_url: form.kind === "digital" ? form.digitalUrl : undefined,
      }),
    onSuccess: (item) => {
      showToast(`${item.title} added.`, "success");
      setDialogOpen(false);
      setForm({ title: "", author: "", isbn: "", kind: "book", totalCopies: "1", digitalUrl: "" });
      queryClient.invalidateQueries({ queryKey: ["library-items"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this item.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteItem(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Item deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["library-items"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this item.", "error");
    },
  });

  const columns: DataTableColumn<LibraryItem>[] = [
    { key: "title", header: "Title", render: (i) => i.title },
    { key: "author", header: "Author", render: (i) => i.author ?? "—" },
    { key: "kind", header: "Kind", render: (i) => <Chip size="small" label={i.kind} variant="outlined" /> },
    {
      key: "copies",
      header: "Copies",
      render: (i) => (i.kind === "book" ? `${i.available_copies} / ${i.total_copies}` : "—"),
    },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (i) => (
        <Stack direction="row" spacing={0.5} justifyContent="flex-end">
          {i.kind === "book" && i.available_copies > 0 ? (
            <Button size="small" onClick={() => setIssueFor(i)}>
              Issue
            </Button>
          ) : null}
          <IconButton
            size="small"
            aria-label="Delete item"
            disabled={deleteMutation.isPending}
            onClick={() => deleteMutation.mutate(i.id)}
          >
            <DeleteOutlineIcon fontSize="small" />
          </IconButton>
        </Stack>
      ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" spacing={2} sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          Catalogue
        </Typography>
        <Stack direction="row" spacing={1.5} alignItems="center">
          <TextField
            size="small"
            placeholder="Search title or author"
            value={q}
            onChange={(e) => {
              setQ(e.target.value);
              setPage(0);
            }}
            sx={{ width: 220 }}
          />
          <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
            Add
          </Button>
        </Stack>
      </Stack>

      <DataTable
        columns={columns}
        rows={itemsQuery.data?.items}
        rowKey={(i) => i.id}
        isLoading={itemsQuery.isPending}
        isFetching={itemsQuery.isFetching && !itemsQuery.isPending}
        error={itemsQuery.error as Error | null}
        onRetry={() => itemsQuery.refetch()}
        emptyMessage="No catalogue items yet."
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

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add catalogue item</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="Title"
              value={form.title}
              onChange={(e) => setForm((f) => ({ ...f, title: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Author"
              value={form.author}
              onChange={(e) => setForm((f) => ({ ...f, author: e.target.value }))}
              fullWidth
              size="small"
            />
            <Stack direction="row" spacing={1} alignItems="center">
              <TextField
                label="ISBN"
                value={form.isbn}
                onChange={(e) => setForm((f) => ({ ...f, isbn: e.target.value }))}
                fullWidth
                size="small"
                placeholder="978-0132350884"
              />
              <Button
                size="small"
                variant="outlined"
                startIcon={<SearchOutlinedIcon />}
                disabled={!form.isbn.trim() || !accessToken}
                onClick={async () => {
                  try {
                    const meta = await lookupIsbn(
                      clientApiOrigin(),
                      accessToken as string,
                      form.isbn.trim(),
                    );
                    setForm((f) => ({
                      ...f,
                      isbn: meta.isbn,
                      title: meta.title || f.title,
                      author: meta.author ?? f.author,
                    }));
                    showToast("Book metadata filled from ISBN.", "success");
                  } catch (err) {
                    showToast(
                      err instanceof ApiError ? err.message : "Could not look up that ISBN.",
                      "error",
                    );
                  }
                }}
                sx={{ flexShrink: 0 }}
              >
                Lookup
              </Button>
            </Stack>
            <TextField
              select
              label="Kind"
              size="small"
              value={form.kind}
              onChange={(e) => setForm((f) => ({ ...f, kind: e.target.value as LibraryItemKind }))}
            >
              <MenuItem value="book">Book</MenuItem>
              <MenuItem value="digital">Digital</MenuItem>
            </TextField>
            {form.kind === "book" ? (
              <TextField
                label="Total copies"
                type="number"
                value={form.totalCopies}
                onChange={(e) => setForm((f) => ({ ...f, totalCopies: e.target.value }))}
                fullWidth
                size="small"
              />
            ) : (
              <TextField
                label="Digital URL"
                value={form.digitalUrl}
                onChange={(e) => setForm((f) => ({ ...f, digitalUrl: e.target.value }))}
                fullWidth
                size="small"
              />
            )}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={
              !form.title ||
              (form.kind === "digital" && !form.digitalUrl) ||
              createMutation.isPending
            }
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>

      {issueFor ? <IssueDialog item={issueFor} onClose={() => setIssueFor(null)} /> : null}
    </GlassCard>
  );
}

function LoansSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [status, setStatus] = useState<"" | "open" | "returned">("open");
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(25);

  const loansQuery = useQuery({
    queryKey: ["library-loans", accessToken, status, page, pageSize],
    queryFn: () =>
      listLoansPage(clientApiOrigin(), accessToken as string, {
        status: status || undefined,
        limit: pageSize,
        offset: page * pageSize,
      }),
    enabled: !!accessToken,
  });

  const returnMutation = useMutation({
    mutationFn: (id: string) => returnLoan(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Loan returned.", "success");
      queryClient.invalidateQueries({ queryKey: ["library-loans"] });
      queryClient.invalidateQueries({ queryKey: ["library-items"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not return this loan.", "error");
    },
  });

  const columns: DataTableColumn<Loan>[] = [
    { key: "item", header: "Item", render: (l) => l.item_title },
    { key: "student", header: "Student", render: (l) => l.student_display_name },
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
        l.returned_at ? null : (
          <Button
            size="small"
            startIcon={<AssignmentReturnOutlinedIcon />}
            disabled={returnMutation.isPending}
            onClick={() => returnMutation.mutate(l.id)}
          >
            Return
          </Button>
        ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          Loans
        </Typography>
        <TextField
          select
          size="small"
          value={status}
          onChange={(e) => {
            setStatus(e.target.value as "" | "open" | "returned");
            setPage(0);
          }}
          sx={{ width: 160 }}
        >
          <MenuItem value="open">Open</MenuItem>
          <MenuItem value="returned">Returned</MenuItem>
          <MenuItem value="">All</MenuItem>
        </TextField>
      </Stack>

      <DataTable
        columns={columns}
        rows={loansQuery.data?.items}
        rowKey={(l) => l.id}
        isLoading={loansQuery.isPending}
        isFetching={loansQuery.isFetching && !loansQuery.isPending}
        error={loansQuery.error as Error | null}
        onRetry={() => loansQuery.refetch()}
        emptyMessage="No loans match this filter."
        pagination={{
          mode: "offset",
          page,
          pageSize,
          total: loansQuery.data?.total ?? 0,
          onPageChange: setPage,
          onPageSizeChange: (nextSize) => {
            setPageSize(nextSize);
            setPage(0);
          },
        }}
      />
    </GlassCard>
  );
}

function FineSettingsSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [dailyFineDollars, setDailyFineDollars] = useState("1.00");
  const [graceDays, setGraceDays] = useState("0");
  const [autoInvoice, setAutoInvoice] = useState(true);

  const settingsQuery = useQuery({
    queryKey: ["library-fine-settings", accessToken],
    queryFn: () => getLibraryFineSettings(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  useEffect(() => {
    if (!settingsQuery.data) return;
    setDailyFineDollars((settingsQuery.data.daily_fine_cents / 100).toFixed(2));
    setGraceDays(String(settingsQuery.data.grace_days));
    setAutoInvoice(settingsQuery.data.auto_invoice_on_return);
  }, [settingsQuery.data]);

  const saveMutation = useMutation({
    mutationFn: () =>
      updateLibraryFineSettings(clientApiOrigin(), accessToken as string, {
        daily_fine_cents: Math.max(0, Math.round(Number(dailyFineDollars || "0") * 100)),
        grace_days: Math.max(0, parseInt(graceDays || "0", 10)),
        auto_invoice_on_return: autoInvoice,
      }),
    onSuccess: () => {
      showToast("Library fine settings saved.", "success");
      queryClient.invalidateQueries({ queryKey: ["library-fine-settings"] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not save fine settings.", "error");
    },
  });

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack spacing={2}>
        <Stack>
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            Overdue fine settings
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Automatically generate a finance invoice when an overdue book is returned past its grace
            period.
          </Typography>
        </Stack>
        <FormControlLabel
          control={
            <Switch checked={autoInvoice} onChange={(e) => setAutoInvoice(e.target.checked)} />
          }
          label="Automatically generate finance invoice on overdue return"
        />
        <Stack direction={{ xs: "column", sm: "row" }} spacing={2}>
          <TextField
            label="Daily fine amount"
            type="number"
            inputProps={{ step: "0.25", min: "0" }}
            size="small"
            fullWidth
            value={dailyFineDollars}
            onChange={(e) => setDailyFineDollars(e.target.value)}
          />
          <TextField
            label="Grace period (days)"
            type="number"
            inputProps={{ min: "0", max: "60" }}
            size="small"
            fullWidth
            value={graceDays}
            onChange={(e) => setGraceDays(e.target.value)}
          />
        </Stack>
        <Stack direction="row" justifyContent="flex-end">
          <Button
            variant="contained"
            disabled={saveMutation.isPending}
            onClick={() => saveMutation.mutate()}
          >
            Save fine settings
          </Button>
        </Stack>
      </Stack>
    </GlassCard>
  );
}

export default function OrganizationLibraryPage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Library
        </Typography>
        <Typography variant="body2" color="text.secondary">
          The catalogue of books and digital resources, ISBN lookup, loans, and automated overdue
          fine invoicing.
        </Typography>
      </Stack>

      <CatalogueSection />
      <LoansSection />
      <FineSettingsSection />
    </Stack>
  );
}
