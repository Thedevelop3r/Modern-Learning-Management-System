"use client";

import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Chip from "@mui/material/Chip";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myExams } from "@/lib/api/exams";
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

  const examsQuery = useQuery({
    queryKey: ["my-exams", accessToken],
    queryFn: () => myExams(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Exams
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Upcoming exams across your active enrollments, soonest first.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={examsQuery.data}
          rowKey={(e) => e.id}
          isLoading={examsQuery.isPending}
          error={examsQuery.error as Error | null}
          onRetry={() => examsQuery.refetch()}
          emptyMessage="No upcoming exams scheduled."
        />
      </GlassCard>
    </Stack>
  );
}
