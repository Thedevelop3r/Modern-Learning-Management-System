"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import AssignmentOutlinedIcon from "@mui/icons-material/AssignmentOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import StudentAssignmentDialog from "@/components/assignments/StudentAssignmentDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myAssignments } from "@/lib/api/assignments";
import { myGpa, myTranscript } from "@/lib/api/gpa";
import { myReportCard } from "@/lib/api/reportCards";
import { myPromotionHistory } from "@/lib/api/promotion";
import type { MyAssignment, PromotionRecord } from "@/lib/api/types";
import { formatAssignmentScore } from "@/lib/format";
import { ApiError } from "@/lib/api/http";
import { triggerBlobDownload } from "@/lib/download";

function GpaSummaryCard() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [downloading, setDownloading] = useState(false);

  const gpaQuery = useQuery({
    queryKey: ["my-gpa", accessToken],
    queryFn: () => myGpa(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  async function downloadTranscript() {
    if (!accessToken) return;
    setDownloading(true);
    try {
      const blob = await myTranscript(clientApiOrigin(), accessToken);
      triggerBlobDownload(blob, "transcript.pdf");
    } catch (error) {
      showToast(
        error instanceof ApiError ? error.message : "Could not download the transcript.",
        "error",
      );
    } finally {
      setDownloading(false);
    }
  }

  async function downloadReportCard(termId: string, termName: string) {
    if (!accessToken) return;
    setDownloading(true);
    try {
      const blob = await myReportCard(clientApiOrigin(), accessToken, termId);
      const safeName = termName.toLowerCase().replace(/[^a-z0-9]+/g, "-");
      triggerBlobDownload(blob, `report-card-${safeName || termId}.pdf`);
    } catch (error) {
      showToast(
        error instanceof ApiError ? error.message : "Could not download the report card.",
        "error",
      );
    } finally {
      setDownloading(false);
    }
  }

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ mb: 2 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          GPA &amp; official records
        </Typography>
        <Button
          size="small"
          startIcon={<DownloadOutlinedIcon />}
          disabled={downloading}
          onClick={downloadTranscript}
        >
          Download transcript
        </Button>
      </Stack>

      {gpaQuery.isPending ? (
        <Typography variant="body2" color="text.secondary">
          Loading…
        </Typography>
      ) : gpaQuery.error ? (
        <Typography variant="body2" color="error">
          {(gpaQuery.error as Error).message}
        </Typography>
      ) : (
        <Stack spacing={1.5}>
          <Typography variant="h4" sx={{ fontWeight: 700 }}>
            {gpaQuery.data?.cgpa?.toFixed(2) ?? "—"}
            <Typography component="span" variant="body2" color="text.secondary" sx={{ ml: 1 }}>
              CGPA · {gpaQuery.data?.total_credit_hours ?? 0} credit hours
            </Typography>
          </Typography>
          <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
            {gpaQuery.data?.terms.map((term) => (
              <Chip
                key={term.term_id}
                size="small"
                variant="outlined"
                icon={<DownloadOutlinedIcon fontSize="small" />}
                label={`${term.term_name}: ${term.gpa.toFixed(2)} (Report card)`}
                disabled={downloading}
                onClick={() => downloadReportCard(term.term_id, term.term_name)}
              />
            ))}
          </Stack>
        </Stack>
      )}
    </GlassCard>
  );
}

function PromotionHistoryCard() {
  const { accessToken } = useAuth();
  const historyQuery = useQuery({
    queryKey: ["my-promotion-history", accessToken],
    queryFn: () => myPromotionHistory(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<PromotionRecord>[] = [
    { key: "term", header: "Term", render: (r) => r.term_name },
    {
      key: "progression",
      header: "Level progression",
      render: (r) => `${r.from_level_name} → ${r.to_level_name ?? "Graduated"}`,
    },
    { key: "outcome", header: "Standing", render: (r) => <StatusChip status={r.outcome} /> },
    {
      key: "cgpa",
      header: "CGPA at review",
      align: "right",
      render: (r) => r.cgpa_at_evaluation.toFixed(2),
    },
  ];

  return (
    <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
      <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
        Academic progression &amp; promotion history
      </Typography>
      <DataTable
        columns={columns}
        rows={historyQuery.data}
        rowKey={(r) => r.id}
        isLoading={historyQuery.isPending}
        error={historyQuery.error as Error | null}
        onRetry={() => historyQuery.refetch()}
        emptyMessage="No promotion evaluations recorded yet."
      />
    </GlassCard>
  );
}

export default function StudentGradesPage() {
  const { accessToken } = useAuth();
  const [statusFilter, setStatusFilter] = useState<"all" | "pending" | "submitted" | "graded">(
    "all",
  );
  const [selectedAssignment, setSelectedAssignment] = useState<MyAssignment | null>(null);

  const assignmentsQuery = useQuery({
    queryKey: ["my-assignments", accessToken],
    queryFn: () => myAssignments(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const filteredAssignments = (assignmentsQuery.data ?? []).filter((a) => {
    if (statusFilter === "pending") return !a.submitted;
    if (statusFilter === "submitted") return a.submitted && a.score === null;
    if (statusFilter === "graded") return a.score !== null;
    return true;
  });

  const columns: DataTableColumn<MyAssignment>[] = [
    { key: "course", header: "Course", render: (a) => `${a.course_code} — ${a.course_title}` },
    { key: "title", header: "Assignment", render: (a) => a.title },
    { key: "due", header: "Due", render: (a) => a.due_at?.slice(0, 10) ?? "—" },
    {
      key: "status",
      header: "Status",
      render: (a) =>
        a.score !== null ? (
          <Chip size="small" color="success" label="Graded" />
        ) : a.submitted ? (
          <Chip size="small" color="info" label="Submitted" />
        ) : (
          <Chip size="small" variant="outlined" label="Pending" />
        ),
    },
    { key: "score", header: "Score", align: "right", render: formatAssignmentScore },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (a) => (
        <Button
          size="small"
          variant={a.submitted ? "text" : "outlined"}
          startIcon={<AssignmentOutlinedIcon />}
          onClick={() => setSelectedAssignment(a)}
        >
          {a.score !== null ? "Feedback" : a.submitted ? "View / Resubmit" : "Submit"}
        </Button>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Grades &amp; assignments
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Track your GPA, submit assignments, and view instructor rubric feedback.
        </Typography>
      </Stack>

      <GpaSummaryCard />

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Stack
          direction={{ xs: "column", sm: "row" }}
          spacing={1.5}
          alignItems={{ sm: "center" }}
          justifyContent="space-between"
          sx={{ mb: 2 }}
        >
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            Assignments
          </Typography>
          <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
            {(["all", "pending", "submitted", "graded"] as const).map((key) => (
              <Chip
                key={key}
                size="small"
                label={key[0].toUpperCase() + key.slice(1)}
                color={statusFilter === key ? "primary" : "default"}
                variant={statusFilter === key ? "filled" : "outlined"}
                onClick={() => setStatusFilter(key)}
              />
            ))}
          </Stack>
        </Stack>
        <DataTable
          columns={columns}
          rows={assignmentsQuery.data ? filteredAssignments : undefined}
          rowKey={(a) => a.id}
          isLoading={assignmentsQuery.isPending}
          error={assignmentsQuery.error as Error | null}
          onRetry={() => assignmentsQuery.refetch()}
          emptyMessage="No assignments match this filter."
        />
      </GlassCard>

      <PromotionHistoryCard />

      {selectedAssignment ? (
        <StudentAssignmentDialog
          assignment={selectedAssignment}
          onClose={() => setSelectedAssignment(null)}
        />
      ) : null}
    </Stack>
  );
}
