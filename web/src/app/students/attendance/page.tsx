"use client";

import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Chip from "@mui/material/Chip";
import LinearProgress from "@mui/material/LinearProgress";
import MenuItem from "@mui/material/MenuItem";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myAttendance, type StudentAttendanceRecord } from "@/lib/api/attendance";

const MIN_ATTENDANCE_PCT = 75;

interface CourseSummary {
  sectionId: string;
  label: string;
  total: number;
  present: number;
  late: number;
  excused: number;
  absent: number;
  ratePct: number;
}

export default function StudentAttendancePage() {
  const { accessToken } = useAuth();
  const [statusFilter, setStatusFilter] = useState<"all" | "present" | "absent" | "late" | "excused">(
    "all",
  );
  const [courseFilter, setCourseFilter] = useState<string>("all");

  const attendanceQuery = useQuery({
    queryKey: ["my-attendance", accessToken],
    queryFn: () => myAttendance(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const records = useMemo(() => attendanceQuery.data ?? [], [attendanceQuery.data]);

  const summaries = useMemo<CourseSummary[]>(() => {
    const bySection = new Map<string, CourseSummary>();
    for (const r of records) {
      let item = bySection.get(r.section_id);
      if (!item) {
        item = {
          sectionId: r.section_id,
          label: `${r.course_code} ${r.section_code} — ${r.course_title}`,
          total: 0,
          present: 0,
          late: 0,
          excused: 0,
          absent: 0,
          ratePct: 100,
        };
        bySection.set(r.section_id, item);
      }
      item.total += 1;
      if (r.status === "present") item.present += 1;
      else if (r.status === "late") item.late += 1;
      else if (r.status === "excused") item.excused += 1;
      else item.absent += 1;
    }
    for (const s of bySection.values()) {
      const attended = s.present + s.late + s.excused;
      s.ratePct = s.total > 0 ? Math.round((attended / s.total) * 100) : 100;
    }
    return Array.from(bySection.values()).sort((a, b) => a.ratePct - b.ratePct);
  }, [records]);

  const lowAttendanceCourses = summaries.filter((s) => s.ratePct < MIN_ATTENDANCE_PCT);

  const filteredRecords = records.filter((r) => {
    if (statusFilter !== "all" && r.status !== statusFilter) return false;
    if (courseFilter !== "all" && r.section_id !== courseFilter) return false;
    return true;
  });

  const columns: DataTableColumn<StudentAttendanceRecord>[] = [
    { key: "date", header: "Date", render: (r) => r.session_date },
    {
      key: "course",
      header: "Course",
      render: (r) => `${r.course_code} ${r.section_code} — ${r.course_title}`,
    },
    { key: "status", header: "Status", render: (r) => <StatusChip status={r.status} /> },
    { key: "note", header: "Note", render: (r) => r.note ?? "—" },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Attendance history
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Per-course attendance percentages, session logs, and minimum-attendance warnings.
        </Typography>
      </Stack>

      {lowAttendanceCourses.length > 0 ? (
        <Alert severity="warning">
          <strong>Attendance below {MIN_ATTENDANCE_PCT}%:</strong>{" "}
          {lowAttendanceCourses.map((c) => `${c.label} (${c.ratePct}%)`).join(", ")}. Please
          contact your instructor or advisor if you have excused absences.
        </Alert>
      ) : null}

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          Breakdown by course
        </Typography>
        {summaries.length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No attendance sessions recorded yet.
          </Typography>
        ) : (
          <Stack spacing={2}>
            {summaries.map((s) => {
              const color =
                s.ratePct >= 85 ? "success" : s.ratePct >= MIN_ATTENDANCE_PCT ? "warning" : "error";
              return (
                <Box
                  key={s.sectionId}
                  sx={{ p: 1.5, borderRadius: 1.5, border: "1px solid", borderColor: "divider" }}
                >
                  <Stack
                    direction={{ xs: "column", sm: "row" }}
                    justifyContent="space-between"
                    alignItems={{ sm: "center" }}
                    spacing={1}
                    sx={{ mb: 1 }}
                  >
                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                      {s.label}
                    </Typography>
                    <Stack direction="row" spacing={0.75} flexWrap="wrap" useFlexGap>
                      <Chip size="small" color={color} label={`${s.ratePct}%`} />
                      <Chip size="small" variant="outlined" label={`Present: ${s.present}`} />
                      <Chip size="small" variant="outlined" label={`Late: ${s.late}`} />
                      <Chip size="small" variant="outlined" label={`Excused: ${s.excused}`} />
                      <Chip size="small" variant="outlined" label={`Absent: ${s.absent}`} />
                    </Stack>
                  </Stack>
                  <LinearProgress
                    variant="determinate"
                    value={s.ratePct}
                    color={color}
                    sx={{ height: 6, borderRadius: 3 }}
                  />
                </Box>
              );
            })}
          </Stack>
        )}
      </GlassCard>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Stack
          direction={{ xs: "column", sm: "row" }}
          spacing={1.5}
          alignItems={{ sm: "center" }}
          justifyContent="space-between"
          sx={{ mb: 2 }}
        >
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            Session log
          </Typography>
          <Stack direction={{ xs: "column", sm: "row" }} spacing={1.5}>
            <TextField
              select
              size="small"
              label="Course"
              sx={{ minWidth: 200 }}
              value={courseFilter}
              onChange={(e) => setCourseFilter(e.target.value)}
            >
              <MenuItem value="all">All courses</MenuItem>
              {summaries.map((s) => (
                <MenuItem key={s.sectionId} value={s.sectionId}>
                  {s.label}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              select
              size="small"
              label="Status"
              sx={{ minWidth: 140 }}
              value={statusFilter}
              onChange={(e) =>
                setStatusFilter(e.target.value as "all" | "present" | "absent" | "late" | "excused")
              }
            >
              <MenuItem value="all">All</MenuItem>
              <MenuItem value="present">Present</MenuItem>
              <MenuItem value="late">Late</MenuItem>
              <MenuItem value="excused">Excused</MenuItem>
              <MenuItem value="absent">Absent</MenuItem>
            </TextField>
          </Stack>
        </Stack>

        <DataTable
          columns={columns}
          rows={attendanceQuery.data ? filteredRecords : undefined}
          rowKey={(r) => r.id}
          isLoading={attendanceQuery.isPending}
          error={attendanceQuery.error as Error | null}
          onRetry={() => attendanceQuery.refetch()}
          emptyMessage="No attendance records match this filter."
        />
      </GlassCard>
    </Stack>
  );
}
