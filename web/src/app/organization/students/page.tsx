"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import IconButton from "@mui/material/IconButton";
import DescriptionOutlinedIcon from "@mui/icons-material/DescriptionOutlined";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import TuneOutlinedIcon from "@mui/icons-material/TuneOutlined";
import WorkspacePremiumOutlinedIcon from "@mui/icons-material/WorkspacePremiumOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import CustomFieldsDialog from "@/components/people/CustomFieldsDialog";
import CertificatesDialog from "@/components/people/CertificatesDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { admitStudent, exportStudentsCsv, listStudentsPage } from "@/lib/api/students";
import { listAcademicYears } from "@/lib/api/academicYears";
import { studentReportCard, studentTranscript } from "@/lib/api/reportCards";
import { ApiError } from "@/lib/api/http";
import { triggerBlobDownload } from "@/lib/download";
import type { Student } from "@/lib/api/types";

function DocumentsDialog({ student, onClose }: { student: Student; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [termId, setTermId] = useState("");
  const [downloading, setDownloading] = useState<"report-card" | "transcript" | null>(null);

  const yearsQuery = useQuery({
    queryKey: ["academic-years", accessToken],
    queryFn: () => listAcademicYears(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });
  const terms = yearsQuery.data?.flatMap((year) => year.terms) ?? [];

  async function download(kind: "report-card" | "transcript") {
    if (!accessToken) return;
    setDownloading(kind);
    try {
      const blob =
        kind === "report-card"
          ? await studentReportCard(clientApiOrigin(), accessToken, student.user_id, termId)
          : await studentTranscript(clientApiOrigin(), accessToken, student.user_id);
      triggerBlobDownload(blob, `${student.student_id}-${kind}.pdf`);
    } catch (error) {
      showToast(
        error instanceof ApiError ? error.message : "Could not download this document.",
        "error",
      );
    } finally {
      setDownloading(null);
    }
  }

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>{student.display_name}&apos;s documents</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField
            select
            label="Term"
            size="small"
            value={termId}
            onChange={(e) => setTermId(e.target.value)}
            disabled={yearsQuery.isPending}
            helperText="Needed for a report card; the transcript covers every published term."
          >
            {terms.map((term) => (
              <MenuItem key={term.id} value={term.id}>
                {term.name}
              </MenuItem>
            ))}
          </TextField>
          <Button
            startIcon={<DownloadOutlinedIcon />}
            disabled={!termId || downloading !== null}
            onClick={() => download("report-card")}
          >
            Download report card
          </Button>
          <Button
            startIcon={<DownloadOutlinedIcon />}
            disabled={downloading !== null}
            onClick={() => download("transcript")}
          >
            Download transcript
          </Button>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}

export default function OrganizationStudentsPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [form, setForm] = useState({ firstName: "", lastName: "", dateOfBirth: "", email: "" });
  const [documentsFor, setDocumentsFor] = useState<Student | null>(null);
  const [customFieldsFor, setCustomFieldsFor] = useState<Student | null>(null);
  const [certificatesFor, setCertificatesFor] = useState<Student | null>(null);

  const columns: DataTableColumn<Student>[] = [
    { key: "student_id", header: "Student ID", render: (s) => s.student_id },
    { key: "name", header: "Name", render: (s) => s.display_name },
    { key: "dob", header: "Date of birth", render: (s) => s.date_of_birth ?? "—" },
    { key: "status", header: "Status", render: (s) => <StatusChip status={s.status} /> },
    {
      key: "custom_fields",
      header: "",
      align: "right",
      render: (s) => (
        <IconButton size="small" aria-label="Custom fields" onClick={() => setCustomFieldsFor(s)}>
          <TuneOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
    {
      key: "documents",
      header: "",
      align: "right",
      render: (s) => (
        <IconButton size="small" onClick={() => setDocumentsFor(s)} aria-label="Documents">
          <DescriptionOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
    {
      key: "certificates",
      header: "",
      align: "right",
      render: (s) => (
        <IconButton size="small" onClick={() => setCertificatesFor(s)} aria-label="Certificates">
          <WorkspacePremiumOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(50);

  const [statusFilter, setStatusFilter] = useState<string>("");
  const [exporting, setExporting] = useState(false);

  const studentsQuery = useQuery({
    queryKey: ["students", accessToken, page, pageSize, statusFilter],
    queryFn: () =>
      listStudentsPage(clientApiOrigin(), accessToken as string, {
        status: statusFilter || undefined,
        limit: pageSize,
        offset: page * pageSize,
      }),
    enabled: !!accessToken,
  });

  async function handleExportCsv() {
    if (!accessToken) return;
    setExporting(true);
    try {
      const blob = await exportStudentsCsv(clientApiOrigin(), accessToken, {
        status: statusFilter || undefined,
      });
      triggerBlobDownload(blob, "students.csv");
    } catch (error) {
      showToast(
        error instanceof ApiError ? error.message : "Could not export students CSV.",
        "error",
      );
    } finally {
      setExporting(false);
    }
  }

  const admitMutation = useMutation({
    mutationFn: () =>
      admitStudent(clientApiOrigin(), accessToken as string, {
        first_name: form.firstName,
        last_name: form.lastName,
        date_of_birth: form.dateOfBirth || undefined,
        email: form.email || undefined,
      }),
    onSuccess: (admitted) => {
      showToast(`${admitted.student.display_name} admitted — temporary password shown once.`, "success");
      setDialogOpen(false);
      setForm({ firstName: "", lastName: "", dateOfBirth: "", email: "" });
      queryClient.invalidateQueries({ queryKey: ["students"] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not admit this student.",
        "error",
      );
    },
  });

  return (
    <Stack spacing={3}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" spacing={2} flexWrap="wrap" useFlexGap>
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Students
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Everyone admitted at this organization.
          </Typography>
        </Stack>
        <Stack direction="row" spacing={1.5} alignItems="center">
          <TextField
            select
            size="small"
            label="Status"
            value={statusFilter}
            onChange={(e) => {
              setStatusFilter(e.target.value);
              setPage(0);
            }}
            sx={{ minWidth: 140 }}
          >
            <MenuItem value="">All statuses</MenuItem>
            <MenuItem value="active">Active</MenuItem>
            <MenuItem value="graduated">Graduated</MenuItem>
            <MenuItem value="withdrawn">Withdrawn</MenuItem>
          </TextField>
          <Button
            variant="outlined"
            startIcon={<DownloadOutlinedIcon />}
            disabled={exporting || !accessToken}
            onClick={handleExportCsv}
          >
            {exporting ? "Exporting…" : "Export CSV"}
          </Button>
          <Button variant="contained" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
            Admit student
          </Button>
        </Stack>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={studentsQuery.data?.items}
          rowKey={(s) => s.user_id}
          isLoading={studentsQuery.isPending}
          isFetching={studentsQuery.isFetching && !studentsQuery.isPending}
          error={studentsQuery.error as Error | null}
          onRetry={() => studentsQuery.refetch()}
          emptyMessage="No students yet — admit the first one above."
          pagination={{
            mode: "offset",
            page,
            pageSize,
            total: studentsQuery.data?.total ?? 0,
            onPageChange: setPage,
            onPageSizeChange: (nextSize) => {
              setPageSize(nextSize);
              setPage(0);
            },
            pageSizeOptions: [25, 50, 100, 200],
          }}
        />
      </GlassCard>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>Admit student</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label="First name"
              value={form.firstName}
              onChange={(e) => setForm((f) => ({ ...f, firstName: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Last name"
              value={form.lastName}
              onChange={(e) => setForm((f) => ({ ...f, lastName: e.target.value }))}
              fullWidth
              size="small"
            />
            <TextField
              label="Date of birth"
              type="date"
              value={form.dateOfBirth}
              onChange={(e) => setForm((f) => ({ ...f, dateOfBirth: e.target.value }))}
              InputLabelProps={{ shrink: true }}
              helperText="Minors need a guardian with recorded consent — not collected by this form yet."
              fullWidth
              size="small"
            />
            <TextField
              label="Email"
              type="email"
              value={form.email}
              onChange={(e) => setForm((f) => ({ ...f, email: e.target.value }))}
              helperText="Leave blank if the student account template generates one."
              fullWidth
              size="small"
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!form.firstName || admitMutation.isPending}
            onClick={() => admitMutation.mutate()}
          >
            Admit
          </Button>
        </DialogActions>
      </Dialog>

      {documentsFor ? (
        <DocumentsDialog student={documentsFor} onClose={() => setDocumentsFor(null)} />
      ) : null}

      {customFieldsFor ? (
        <CustomFieldsDialog
          subjectType="student"
          userId={customFieldsFor.user_id}
          displayName={customFieldsFor.display_name}
          onClose={() => setCustomFieldsFor(null)}
        />
      ) : null}

      {certificatesFor ? (
        <CertificatesDialog
          studentId={certificatesFor.user_id}
          displayName={certificatesFor.display_name}
          onClose={() => setCertificatesFor(null)}
        />
      ) : null}
    </Stack>
  );
}
