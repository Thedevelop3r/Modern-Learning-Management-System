"use client";

import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { listAtRiskStudents } from "@/lib/api/atRisk";
import type { AtRiskStudent } from "@/lib/api/types";

function percent(value: number | null): string {
  return value === null ? "—" : `${Math.round(value * 100)}%`;
}

const columns: DataTableColumn<AtRiskStudent>[] = [
  { key: "student", header: "Student", render: (s) => `${s.display_name} (${s.student_id})` },
  {
    key: "attendance",
    header: "Attendance",
    render: (s) => (
      <Stack direction="row" spacing={0.5} alignItems="center">
        <span>{percent(s.attendance_rate)}</span>
        {s.attendance_flag ? <Chip size="small" color="warning" label="Low" /> : null}
      </Stack>
    ),
  },
  {
    key: "missed",
    header: "Missed submissions",
    render: (s) => (
      <Stack direction="row" spacing={0.5} alignItems="center">
        <span>{s.missed_submissions}</span>
        {s.submissions_flag ? <Chip size="small" color="warning" label="High" /> : null}
      </Stack>
    ),
  },
  {
    key: "trend",
    header: "Grade trend",
    render: (s) => (
      <Stack direction="row" spacing={0.5} alignItems="center">
        <span>{s.grade_trend === null ? "—" : s.grade_trend.toFixed(1)}</span>
        {s.grade_flag ? <Chip size="small" color="warning" label="Declining" /> : null}
      </Stack>
    ),
  },
  {
    key: "at_risk",
    header: "",
    align: "right",
    render: (s) => (s.at_risk ? <Chip size="small" color="error" label="At risk" /> : null),
  },
];

export default function AtRiskDialog({
  sectionId,
  sectionLabel,
  onClose,
}: {
  sectionId: string;
  sectionLabel: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();

  const atRiskQuery = useQuery({
    queryKey: ["at-risk-students", sectionId, accessToken],
    queryFn: () => listAtRiskStudents(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken,
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{sectionLabel} — at-risk students</DialogTitle>
      <DialogContent>
        <DataTable
          columns={columns}
          rows={atRiskQuery.data}
          rowKey={(s) => s.student_user_id}
          isLoading={atRiskQuery.isPending}
          error={atRiskQuery.error as Error | null}
          onRetry={() => atRiskQuery.refetch()}
          emptyMessage="No students enrolled in this section yet."
        />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}
