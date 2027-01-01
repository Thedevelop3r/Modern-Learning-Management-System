"use client";

import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Chip from "@mui/material/Chip";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myCalendar } from "@/lib/api/calendar";
import type { CalendarEvent } from "@/lib/api/types";

const KIND_COLOR: Record<string, "primary" | "secondary" | "warning" | "error" | "info" | "success"> = {
  class: "primary",
  assignment: "secondary",
  quiz: "warning",
  exam: "error",
  live_session: "info",
  meeting: "success",
};

const KIND_LABEL: Record<string, string> = {
  class: "Class",
  assignment: "Assignment",
  quiz: "Quiz",
  exam: "Exam",
  live_session: "Live class",
  meeting: "Meeting",
  holiday: "Holiday",
};

export function formatCalendarKind(kind: string): string {
  return KIND_LABEL[kind] ?? kind;
}

export function formatCalendarCourse(e: CalendarEvent): string {
  if (!e.course_code) return "—";
  return e.section_code ? `${e.course_code} (${e.section_code})` : e.course_code;
}

export function formatCalendarWhen(e: CalendarEvent): string {
  return e.ends_at
    ? `${e.starts_at.replace("T", " ")}–${e.ends_at.slice(11, 16)}`
    : e.starts_at.replace("T", " ");
}

export const calendarColumns: DataTableColumn<CalendarEvent>[] = [
  {
    key: "kind",
    header: "Type",
    render: (e) => (
      <Chip size="small" label={formatCalendarKind(e.kind)} color={KIND_COLOR[e.kind] ?? "default"} />
    ),
  },
  { key: "title", header: "Title", render: (e) => e.title },
  { key: "course", header: "Course / Group", render: formatCalendarCourse },
  { key: "when", header: "When", render: formatCalendarWhen },
  { key: "location", header: "Location", render: (e) => e.location ?? "—" },
];

type CalendarPageViewProps = {
  title?: string;
  subtitle: string;
  filterKinds?: string[];
  emptyMessage?: string;
};

export default function CalendarPageView({
  title = "Calendar",
  subtitle,
  filterKinds,
  emptyMessage = "Nothing on your calendar in this window.",
}: CalendarPageViewProps) {
  const { accessToken } = useAuth();
  const [selectedKind, setSelectedKind] = useState<string>("all");

  const calendarQuery = useQuery({
    queryKey: ["my-calendar", accessToken],
    queryFn: () => myCalendar(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const rows = useMemo(() => {
    const data = calendarQuery.data;
    if (!data) return undefined;
    if (selectedKind === "all") return data;
    return data.filter((e) => e.kind === selectedKind);
  }, [calendarQuery.data, selectedKind]);

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          {title}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {subtitle}
        </Typography>
      </Stack>

      {filterKinds && filterKinds.length > 0 && (
        <Stack direction="row" spacing={1} useFlexGap flexWrap="wrap">
          <Chip
            size="small"
            label="All"
            variant={selectedKind === "all" ? "filled" : "outlined"}
            color={selectedKind === "all" ? "primary" : "default"}
            onClick={() => setSelectedKind("all")}
          />
          {filterKinds.map((kind) => (
            <Chip
              key={kind}
              size="small"
              label={formatCalendarKind(kind)}
              variant={selectedKind === kind ? "filled" : "outlined"}
              color={selectedKind === kind ? (KIND_COLOR[kind] ?? "primary") : "default"}
              onClick={() => setSelectedKind(kind)}
            />
          ))}
        </Stack>
      )}

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={calendarColumns}
          rows={rows}
          rowKey={(e) => e.id}
          isLoading={calendarQuery.isPending}
          error={calendarQuery.error as Error | null}
          onRetry={() => calendarQuery.refetch()}
          emptyMessage={emptyMessage}
        />
      </GlassCard>
    </Stack>
  );
}
