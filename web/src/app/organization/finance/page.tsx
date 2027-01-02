"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import IconButton from "@mui/material/IconButton";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Chip from "@mui/material/Chip";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import ReceiptLongOutlinedIcon from "@mui/icons-material/ReceiptLongOutlined";
import GlassCard from "@/components/ui/GlassCard";
import FeeRemindersSection from "@/components/finance/FeeRemindersSection";
import PaymentGatewaysSection from "@/components/finance/PaymentGatewaysSection";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  createFeeStructure,
  createInvoice,
  deleteFeeStructure,
  generateInvoices,
  listDefaulters,
  listFeeStructures,
  listInvoices,
  markInvoicePaid,
  waiveInvoice,
} from "@/lib/api/finance";
import { listAcademicYears } from "@/lib/api/academicYears";
import { listStudents } from "@/lib/api/students";
import { ApiError } from "@/lib/api/http";
import type { FeeStructure, Invoice, InvoiceStatus } from "@/lib/api/types";

function FeeStructuresSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ termId: "", category: "", amount: "", dueOn: "" });

  const structuresQuery = useQuery({
    queryKey: ["fee-structures", accessToken],
    queryFn: () => listFeeStructures(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const yearsQuery = useQuery({
    queryKey: ["academic-years", accessToken],
    queryFn: () => listAcademicYears(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });
  const terms = yearsQuery.data?.flatMap((year) => year.terms) ?? [];

  const createMutation = useMutation({
    mutationFn: () =>
      createFeeStructure(clientApiOrigin(), accessToken as string, {
        term_id: form.termId,
        category: form.category,
        amount: Number(form.amount),
        due_on: form.dueOn,
      }),
    onSuccess: () => {
      showToast("Fee structure added.", "success");
      setDialogOpen(false);
      setForm({ termId: "", category: "", amount: "", dueOn: "" });
      queryClient.invalidateQueries({ queryKey: ["fee-structures"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this fee structure.", "error");
    },
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteFeeStructure(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Fee structure deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["fee-structures"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this fee structure.", "error");
    },
  });

  const generateMutation = useMutation({
    mutationFn: (id: string) => generateInvoices(clientApiOrigin(), accessToken as string, id),
    onSuccess: (result) => {
      showToast(`${result.created.length} invoice(s) generated.`, "success");
      queryClient.invalidateQueries({ queryKey: ["invoices"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not generate invoices.", "error");
    },
  });

  const columns: DataTableColumn<FeeStructure>[] = [
    { key: "category", header: "Category", render: (s) => s.category },
    { key: "amount", header: "Amount", render: (s) => s.amount.toFixed(2) },
    { key: "due", header: "Due", render: (s) => s.due_on },
    { key: "scope", header: "Scope", render: (s) => (s.program_id ? "One program" : "Org-wide") },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (s) => (
        <Stack direction="row" spacing={0.5} justifyContent="flex-end">
          <Button
            size="small"
            startIcon={<ReceiptLongOutlinedIcon />}
            disabled={generateMutation.isPending}
            onClick={() => generateMutation.mutate(s.id)}
          >
            Generate invoices
          </Button>
          <IconButton
            size="small"
            aria-label="Delete fee structure"
            disabled={deleteMutation.isPending}
            onClick={() => deleteMutation.mutate(s.id)}
          >
            <DeleteOutlineIcon fontSize="small" />
          </IconButton>
        </Stack>
      ),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          Fee structures
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>

      <DataTable
        columns={columns}
        rows={structuresQuery.data}
        rowKey={(s) => s.id}
        isLoading={structuresQuery.isPending}
        error={structuresQuery.error as Error | null}
        onRetry={() => structuresQuery.refetch()}
        emptyMessage="No fee structures yet."
      />

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add fee structure</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              select
              label="Term"
              size="small"
              value={form.termId}
              onChange={(e) => setForm((f) => ({ ...f, termId: e.target.value }))}
              disabled={yearsQuery.isPending}
            >
              {terms.map((term) => (
                <MenuItem key={term.id} value={term.id}>
                  {term.name}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              label="Category"
              value={form.category}
              onChange={(e) => setForm((f) => ({ ...f, category: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Amount"
              type="number"
              value={form.amount}
              onChange={(e) => setForm((f) => ({ ...f, amount: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Due on"
              type="date"
              value={form.dueOn}
              onChange={(e) => setForm((f) => ({ ...f, dueOn: e.target.value }))}
              InputLabelProps={{ shrink: true }}
              helperText="Applies org-wide — a program-specific structure isn't selectable from this form yet."
              fullWidth
              size="small"
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.termId || !form.category || !form.amount || !form.dueOn || createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </GlassCard>
  );
}

function MarkPaidDialog({ invoice, onClose }: { invoice: Invoice; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [note, setNote] = useState("");

  const mutation = useMutation({
    mutationFn: () =>
      markInvoicePaid(clientApiOrigin(), accessToken as string, invoice.id, { note: note || undefined }),
    onSuccess: () => {
      showToast("Invoice marked paid.", "success");
      queryClient.invalidateQueries({ queryKey: ["invoices"] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not mark this invoice paid.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Mark &quot;{invoice.description}&quot; paid</DialogTitle>
      <DialogContent>
        <TextField
          label="Note"
          value={note}
          onChange={(e) => setNote(e.target.value)}
          fullWidth
          size="small"
          sx={{ mt: 1 }}
          helperText="e.g. Paid in cash at the front office."
        />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={mutation.isPending} onClick={() => mutation.mutate()}>
          Mark paid
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function InvoicesSection() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [statusFilter, setStatusFilter] = useState<InvoiceStatus | "">("pending");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [payingFor, setPayingFor] = useState<Invoice | null>(null);
  const [form, setForm] = useState({ studentId: "", termId: "", description: "", amount: "", dueOn: "" });

  const invoicesQuery = useQuery({
    queryKey: ["invoices", accessToken, statusFilter],
    queryFn: () =>
      listInvoices(clientApiOrigin(), accessToken as string, { status: statusFilter || undefined }),
    enabled: !!accessToken,
  });

  const studentsQuery = useQuery({
    queryKey: ["students", accessToken],
    queryFn: () => listStudents(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const yearsQuery = useQuery({
    queryKey: ["academic-years", accessToken],
    queryFn: () => listAcademicYears(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });
  const terms = yearsQuery.data?.flatMap((year) => year.terms) ?? [];

  const createMutation = useMutation({
    mutationFn: () =>
      createInvoice(clientApiOrigin(), accessToken as string, {
        student_user_id: form.studentId,
        term_id: form.termId,
        description: form.description,
        amount: Number(form.amount),
        due_on: form.dueOn,
      }),
    onSuccess: () => {
      showToast("Invoice created.", "success");
      setDialogOpen(false);
      setForm({ studentId: "", termId: "", description: "", amount: "", dueOn: "" });
      queryClient.invalidateQueries({ queryKey: ["invoices"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not create this invoice.", "error");
    },
  });

  const waiveMutation = useMutation({
    mutationFn: (id: string) => waiveInvoice(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Invoice waived.", "success");
      queryClient.invalidateQueries({ queryKey: ["invoices"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not waive this invoice.", "error");
    },
  });

  const columns: DataTableColumn<Invoice>[] = [
    { key: "student", header: "Student", render: (i) => `${i.student_name} (${i.student_id})` },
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
    {
      key: "actions",
      header: "",
      align: "right",
      render: (i) =>
        i.status === "pending" ? (
          <Stack direction="row" spacing={0.5} justifyContent="flex-end">
            <Button size="small" onClick={() => setPayingFor(i)}>
              Mark paid
            </Button>
            <Button size="small" color="error" disabled={waiveMutation.isPending} onClick={() => waiveMutation.mutate(i.id)}>
              Waive
            </Button>
          </Stack>
        ) : null,
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          Invoices
        </Typography>
        <Stack direction="row" spacing={1}>
          <TextField
            select
            size="small"
            value={statusFilter}
            onChange={(e) => setStatusFilter(e.target.value as InvoiceStatus | "")}
            sx={{ width: 140 }}
          >
            <MenuItem value="pending">Pending</MenuItem>
            <MenuItem value="paid">Paid</MenuItem>
            <MenuItem value="waived">Waived</MenuItem>
            <MenuItem value="">All</MenuItem>
          </TextField>
          <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
            Add
          </Button>
        </Stack>
      </Stack>

      <DataTable
        columns={columns}
        rows={invoicesQuery.data}
        rowKey={(i) => i.id}
        isLoading={invoicesQuery.isPending}
        error={invoicesQuery.error as Error | null}
        onRetry={() => invoicesQuery.refetch()}
        emptyMessage="Nothing matches this filter."
      />

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Add ad-hoc invoice</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              select
              label="Student"
              size="small"
              value={form.studentId}
              onChange={(e) => setForm((f) => ({ ...f, studentId: e.target.value }))}
              disabled={studentsQuery.isPending}
            >
              {(studentsQuery.data ?? []).map((student) => (
                <MenuItem key={student.user_id} value={student.user_id}>
                  {student.display_name} ({student.student_id})
                </MenuItem>
              ))}
            </TextField>
            <TextField
              select
              label="Term"
              size="small"
              value={form.termId}
              onChange={(e) => setForm((f) => ({ ...f, termId: e.target.value }))}
              disabled={yearsQuery.isPending}
            >
              {terms.map((term) => (
                <MenuItem key={term.id} value={term.id}>
                  {term.name}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              label="Description"
              value={form.description}
              onChange={(e) => setForm((f) => ({ ...f, description: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Amount"
              type="number"
              value={form.amount}
              onChange={(e) => setForm((f) => ({ ...f, amount: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Due on"
              type="date"
              value={form.dueOn}
              onChange={(e) => setForm((f) => ({ ...f, dueOn: e.target.value }))}
              InputLabelProps={{ shrink: true }}
              fullWidth
              size="small"
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={
              !form.studentId ||
              !form.termId ||
              !form.description ||
              !form.amount ||
              !form.dueOn ||
              createMutation.isPending
            }
            onClick={() => createMutation.mutate()}
          >
            Add
          </Button>
        </DialogActions>
      </Dialog>

      {payingFor ? <MarkPaidDialog invoice={payingFor} onClose={() => setPayingFor(null)} /> : null}
    </GlassCard>
  );
}

function DefaultersSection() {
  const { accessToken } = useAuth();

  const defaultersQuery = useQuery({
    queryKey: ["defaulters", accessToken],
    queryFn: () => listDefaulters(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<{
    student_user_id: string;
    student_name: string;
    student_id: string;
    overdue_count: number;
    overdue_total: number;
  }>[] = [
    { key: "student", header: "Student", render: (d) => `${d.student_name} (${d.student_id})` },
    { key: "count", header: "Overdue invoices", align: "right", render: (d) => d.overdue_count },
    { key: "total", header: "Total owed", align: "right", render: (d) => d.overdue_total.toFixed(2) },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
        Defaulters
      </Typography>
      <DataTable
        columns={columns}
        rows={defaultersQuery.data}
        rowKey={(d) => d.student_user_id}
        isLoading={defaultersQuery.isPending}
        error={defaultersQuery.error as Error | null}
        onRetry={() => defaultersQuery.refetch()}
        emptyMessage="No overdue invoices."
      />
    </GlassCard>
  );
}

export default function OrganizationFinancePage() {
  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Finance
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Fee structures, invoices, defaulters, online payment gateways, and manual bank-transfer
          receipt approvals.
        </Typography>
      </Stack>

      <FeeStructuresSection />
      <InvoicesSection />
      <DefaultersSection />
      <PaymentGatewaysSection />
      <FeeRemindersSection />
    </Stack>
  );
}
