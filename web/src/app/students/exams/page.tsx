"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import Stack from "@mui/material/Stack";
import Tab from "@mui/material/Tab";
import Tabs from "@mui/material/Tabs";
import Typography from "@mui/material/Typography";
import DownloadOutlinedIcon from "@mui/icons-material/DownloadOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myExamAdmitCard, myExamHistory, myExams } from "@/lib/api/exams";
import { ApiError } from "@/lib/api/http";
import { triggerBlobDownload } from "@/lib/download";
import type { MyExam } from "@/lib/api/types";

const columns: DataTableColumn<MyExam>[] = [
  { key: "course", header: "Course", render: (e) => `${e.course_code} — ${e.course_title}` },
  { key: "title", header: "Exam", render: (e) => e.title },
  { key: "date", header: "Date", render: (e) => `${e.exam_date} · ${e.starts_at}–${e.effective_ends_at}` },
  { key: "room", header: "Room", render: (e) => e.room ?? "—" },
  {
    key: "seat",
    header: "Seat",
    render: (e) =>
      e.seat_number ?? <Chip size="small" label="Not assigned" variant="outlined" />,
  },
  {
    key: "accommodation",
    header: "Accommodation",
    render: (e) =>
      e.extra_minutes || e.break_minutes ? (
        <Chip
          size="small"
          color="info"
          label={`+${e.extra_minutes}m, +${e.break_minutes}m break`}
        />
      ) : (
        "—"
      ),
  },
];

export default function StudentExamsPage() {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [tab, setTab] = useState<"upcoming" | "past">("upcoming");
  const [downloading, setDownloading] = useState(false);

  const upcomingQuery = useQuery({
    queryKey: ["my-exams", accessToken],
    queryFn: () => myExams(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const historyQuery = useQuery({
    queryKey: ["my-exam-history", accessToken],
    queryFn: () => myExamHistory(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken && tab === "past",
  });

  async function handleDownloadAdmitCard() {
    if (!accessToken) return;
    setDownloading(true);
    try {
      const blob = await myExamAdmitCard(clientApiOrigin(), accessToken);
      triggerBlobDownload(blob, "exam-admit-card.pdf");
    } catch (err) {
      showToast(
        err instanceof ApiError ? err.message : "Could not download admit card.",
        "error",
      );
    } finally {
      setDownloading(false);
    }
  }

  return (
    <Stack spacing={3}>
      <Stack
        direction={{ xs: "column", sm: "row" }}
        spacing={2}
        alignItems={{ sm: "center" }}
        justifyContent="space-between"
      >
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Exams
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Upcoming exam schedule, room and seat assignments, admit card PDF, and past exams.
          </Typography>
        </Stack>
        <Button
          variant="contained"
          size="small"
          startIcon={<DownloadOutlinedIcon />}
          disabled={downloading}
          onClick={handleDownloadAdmitCard}
        >
          Download admit card (PDF)
        </Button>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Tabs value={tab} onChange={(_, v) => setTab(v)} sx={{ mb: 2 }}>
          <Tab label={`Upcoming (${upcomingQuery.data?.length ?? 0})`} value="upcoming" />
          <Tab label="Past exams" value="past" />
        </Tabs>

        {tab === "upcoming" ? (
          <DataTable
            columns={columns}
            rows={upcomingQuery.data}
            rowKey={(e) => e.id}
            isLoading={upcomingQuery.isPending}
            error={upcomingQuery.error as Error | null}
            onRetry={() => upcomingQuery.refetch()}
            emptyMessage="No upcoming exams scheduled."
          />
        ) : (
          <DataTable
            columns={columns}
            rows={historyQuery.data}
            rowKey={(e) => e.id}
            isLoading={historyQuery.isPending}
            error={historyQuery.error as Error | null}
            onRetry={() => historyQuery.refetch()}
            emptyMessage="No past exams recorded yet."
          />
        )}
      </GlassCard>
    </Stack>
  );
}
