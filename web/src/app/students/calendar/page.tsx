"use client";

import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Chip from "@mui/material/Chip";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myCalendar } from "@/lib/api/calendar";
import type { CalendarEvent } from "@/lib/api/types";

const KIND_COLOR: Record<string, "primary" | "secondary" | "warning" | "error"> = {
  class: "primary",
  assignment: "secondary",
  quiz: "warning",
  exam: "error",
};

const columns: DataTableColumn<CalendarEvent>[] = [
  {
    key: "kind",
    header: "Type",
    render: (e) => <Chip size="small" label={e.kind} color={KIND_COLOR[e.kind] ?? "default"} />,
  },
  { key: "title", header: "Title", render: (e) => e.title },
  { key: "course", header: "Course", render: (e) => `${e.course_code} (${e.section_code})` },
  {
    key: "when",
    header: "When",
    render: (e) => (e.ends_at ? `${e.starts_at.replace("T", " ")}–${e.ends_at.slice(11, 16)}` : e.starts_at.replace("T", " ")),
  },
  { key: "location", header: "Location", render: (e) => e.location ?? "—" },
];

export default function StudentCalendarPage() {
  const { accessToken } = useAuth();

  const calendarQuery = useQuery({
    queryKey: ["my-calendar", accessToken],
    queryFn: () => myCalendar(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Calendar
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Classes, assignment and quiz deadlines, and exams — 30 days back to 180 days ahead.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={calendarQuery.data}
          rowKey={(e) => e.id}
          isLoading={calendarQuery.isPending}
          error={calendarQuery.error as Error | null}
          onRetry={() => calendarQuery.refetch()}
          emptyMessage="Nothing on your calendar in this window."
        />
      </GlassCard>
    </Stack>
  );
}
