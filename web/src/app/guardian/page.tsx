"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Tabs from "@mui/material/Tabs";
import Tab from "@mui/material/Tab";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import { viz } from "@/theme/tokens";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  guardianStudentAnnouncements,
  guardianStudentAttendance,
  guardianStudentGpa,
  guardianStudentInvoices,
  guardianStudentReportCard,
  guardianStudentTranscript,
  myGuardianStudents,
} from "@/lib/api/guardian";
import { ApiError } from "@/lib/api/http";
import { triggerBlobDownload } from "@/lib/download";
import type { GuardianAnnouncement, GuardianAttendanceRecord, Invoice } from "@/lib/api/types";

function AttendanceTab({ studentId }: { studentId: string }) {
  const { accessToken } = useAuth();
  const query = useQuery({
    queryKey: ["guardian-attendance", studentId, accessToken],
    queryFn: () => guardianStudentAttendance(clientApiOrigin(), accessToken as string, studentId),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<GuardianAttendanceRecord>[] = [
    { key: "date", header: "Date", render: (r) => r.session_date },
    { key: "course", header: "Course", render: (r) => `${r.course_code} — ${r.course_title}` },
    { key: "section", header: "Section", render: (r) => r.section_code },
    { key: "status", header: "Status", render: (r) => <StatusChip status={r.status} /> },
    { key: "note", header: "Note", render: (r) => r.note ?? "—" },
  ];

  return (
    <DataTable
      columns={columns}
      rows={query.data}
      rowKey={(r) => r.id}
      isLoading={query.isPending}
      error={query.error as Error | null}
      onRetry={() => query.refetch()}
      emptyMessage="No attendance recorded yet."
    />
  );
}

function GradesTab({ studentId, studentLabel }: { studentId: string; studentLabel: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [termId, setTermId] = useState("");
  const [downloading, setDownloading] = useState<"report-card" | "transcript" | null>(null);

  const gpaQuery = useQuery({
    queryKey: ["guardian-gpa", studentId, accessToken],
    queryFn: () => guardianStudentGpa(clientApiOrigin(), accessToken as string, studentId),
    enabled: !!accessToken,
  });
  const terms = gpaQuery.data?.terms ?? [];

  async function download(kind: "report-card" | "transcript") {
    if (!accessToken) return;
    setDownloading(kind);
    try {
      const blob =
        kind === "report-card"
          ? await guardianStudentReportCard(clientApiOrigin(), accessToken, studentId, termId)
          : await guardianStudentTranscript(clientApiOrigin(), accessToken, studentId);
      triggerBlobDownload(blob, `${studentLabel}-${kind}.pdf`);
    } catch (error) {
      showToast(
        error instanceof ApiError ? error.message : "Could not download this document.",
        "error",
      );
    } finally {
      setDownloading(null);
    }
  }

  if (gpaQuery.isPending) {
    return (
      <Stack sx={{ py: 4, alignItems: "center" }}>
        <CircularProgress size={28} />
      </Stack>
    );
  }
  if (gpaQuery.error) {
    return (
      <Typography variant="body2" color="error">
        {(gpaQuery.error as Error).message}
      </Typography>
    );
  }

  return (
    <Stack spacing={2.5}>
      <Stack spacing={1.5}>
        <Typography variant="h4" sx={{ fontWeight: 700 }}>
          {gpaQuery.data?.cgpa?.toFixed(2) ?? "—"}
          <Typography component="span" variant="body2" color="text.secondary" sx={{ ml: 1 }}>
            CGPA · {gpaQuery.data?.total_credit_hours ?? 0} credit hours
          </Typography>
        </Typography>
        <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
          {terms.map((term) => (
            <Chip
              key={term.term_id}
              size="small"
              variant="outlined"
              label={`${term.term_name}: ${term.gpa.toFixed(2)}`}
            />
          ))}
        </Stack>
      </Stack>

      <Stack direction={{ xs: "column", sm: "row" }} spacing={1.5} alignItems={{ sm: "center" }}>
        <TextField
          select
          label="Term (for the report card)"
          size="small"
          value={termId}
          onChange={(e) => setTermId(e.target.value)}
          sx={{ minWidth: 220 }}
        >
          {terms.map((term) => (
            <MenuItem key={term.term_id} value={term.term_id}>
              {term.term_name}
            </MenuItem>
          ))}
        </TextField>
        <Button
          size="small"
          startIcon={<DownloadOutlinedIcon />}
          disabled={!termId || downloading !== null}
          onClick={() => download("report-card")}
        >
          Report card
        </Button>
        <Button
          size="small"
          startIcon={<DownloadOutlinedIcon />}
          disabled={downloading !== null}
          onClick={() => download("transcript")}
        >
          Transcript
        </Button>
      </Stack>
    </Stack>
  );
}

function AnnouncementsTab({ studentId }: { studentId: string }) {
  const { accessToken } = useAuth();
  const query = useQuery({
    queryKey: ["guardian-announcements", studentId, accessToken],
    queryFn: () => guardianStudentAnnouncements(clientApiOrigin(), accessToken as string, studentId),
    enabled: !!accessToken,
  });

  if (query.isPending) {
    return (
      <Stack sx={{ py: 4, alignItems: "center" }}>
        <CircularProgress size={28} />
      </Stack>
    );
  }
  if (query.error) {
    return (
      <Typography variant="body2" color="error">
        {(query.error as Error).message}
      </Typography>
    );
  }
  const announcements: GuardianAnnouncement[] = query.data ?? [];
  if (announcements.length === 0) {
    return (
      <Typography variant="body2" color="text.secondary">
        No announcements yet.
      </Typography>
    );
  }

  return (
    <Stack spacing={1.5}>
      {announcements.map((a) => (
        <Stack key={a.id} spacing={0.5} sx={{ pb: 1.5, borderBottom: "1px solid", borderColor: "divider" }}>
          <Stack direction="row" spacing={1} alignItems="center">
            <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
              {a.title}
            </Typography>
            {a.scope_label ? <Chip size="small" variant="outlined" label={a.scope_label} /> : null}
          </Stack>
          <Typography variant="body2" color="text.secondary">
            {a.body}
          </Typography>
          <Typography variant="caption" color="text.secondary">
            {a.created_by_name} · {new Date(a.created_at).toLocaleString()}
          </Typography>
        </Stack>
      ))}
    </Stack>
  );
}

function InvoicesTab({ studentId }: { studentId: string }) {
  const { accessToken } = useAuth();
  const query = useQuery({
    queryKey: ["guardian-invoices", studentId, accessToken],
    queryFn: () => guardianStudentInvoices(clientApiOrigin(), accessToken as string, studentId),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<Invoice>[] = [
    { key: "description", header: "Description", render: (i) => i.description },
    { key: "amount", header: "Amount", align: "right", render: (i) => i.amount.toFixed(2) },
    { key: "due", header: "Due", render: (i) => i.due_on },
    {
      key: "status",
      header: "Status",
      render: (i) => (
        <Stack direction="row" spacing={1} alignItems="center">
          <StatusChip status={i.status} />
          {i.overdue ? (
            <Chip
              size="small"
              label="Overdue"
              sx={{
                fontWeight: 600,
                color: viz.status.critical,
                bgcolor: `${viz.status.critical}1f`,
                border: `1px solid ${viz.status.critical}40`,
              }}
            />
          ) : null}
        </Stack>
      ),
    },
  ];

  return (
    <DataTable
      columns={columns}
      rows={query.data}
      rowKey={(i) => i.id}
      isLoading={query.isPending}
      error={query.error as Error | null}
      onRetry={() => query.refetch()}
      emptyMessage="No invoices yet."
    />
  );
}

export default function GuardianOverviewPage() {
  const { accessToken } = useAuth();
  const [selectedId, setSelectedId] = useState("");
  const [tab, setTab] = useState(0);

  const studentsQuery = useQuery({
    queryKey: ["guardian-students", accessToken],
    queryFn: () => myGuardianStudents(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const students = studentsQuery.data ?? [];
  const selected = students.find((s) => s.user_id === selectedId) ?? students[0];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Guardian portal
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Attendance, grades, announcements and fee status for your own linked students.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        {studentsQuery.isPending ? (
          <Stack sx={{ py: 4, alignItems: "center" }}>
            <CircularProgress size={28} />
          </Stack>
        ) : studentsQuery.error ? (
          <Stack sx={{ py: 4, alignItems: "center", gap: 1.5 }}>
            <Typography variant="body2" color="error">
              {(studentsQuery.error as Error).message}
            </Typography>
            <Button size="small" onClick={() => studentsQuery.refetch()}>
              Try again
            </Button>
          </Stack>
        ) : students.length === 0 ? (
          <Typography variant="body2" color="text.secondary" sx={{ py: 2 }}>
            No students are linked to your account yet. Contact your organisation&apos;s admin office
            if this doesn&apos;t look right.
          </Typography>
        ) : (
          <Stack spacing={2.5}>
            {students.length > 1 ? (
              <TextField
                select
                label="Student"
                size="small"
                value={selected?.user_id ?? ""}
                onChange={(e) => setSelectedId(e.target.value)}
                sx={{ maxWidth: 280 }}
              >
                {students.map((s) => (
                  <MenuItem key={s.user_id} value={s.user_id}>
                    {s.display_name} ({s.student_id})
                  </MenuItem>
                ))}
              </TextField>
            ) : (
              <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                {selected?.display_name} ({selected?.student_id})
              </Typography>
            )}

            {selected ? (
              <>
                <Tabs value={tab} onChange={(_, value) => setTab(value)}>
                  <Tab label="Attendance" />
                  <Tab label="Grades" />
                  <Tab label="Announcements" />
                  <Tab label="Invoices" />
                </Tabs>

                {tab === 0 ? <AttendanceTab studentId={selected.user_id} /> : null}
                {tab === 1 ? (
                  <GradesTab studentId={selected.user_id} studentLabel={selected.student_id} />
                ) : null}
                {tab === 2 ? <AnnouncementsTab studentId={selected.user_id} /> : null}
                {tab === 3 ? <InvoicesTab studentId={selected.user_id} /> : null}
              </>
            ) : null}
          </Stack>
        )}
      </GlassCard>
    </Stack>
  );
}
