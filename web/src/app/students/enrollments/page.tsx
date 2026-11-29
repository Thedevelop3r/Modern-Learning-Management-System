"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import IconButton from "@mui/material/IconButton";
import MenuBookOutlinedIcon from "@mui/icons-material/MenuBookOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import LessonViewerDialog from "@/components/content/LessonViewerDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myEnrollments } from "@/lib/api/enrollments";
import type { EnrollmentWithSection } from "@/lib/api/types";

export default function StudentEnrollmentsPage() {
  const { accessToken } = useAuth();
  const [lessonsFor, setLessonsFor] = useState<EnrollmentWithSection | null>(null);

  const columns: DataTableColumn<EnrollmentWithSection>[] = [
    { key: "course", header: "Course", render: (e) => `${e.course_code} — ${e.course_title}` },
    { key: "section", header: "Section", render: (e) => e.section_code },
    { key: "term", header: "Term", render: (e) => e.term_name },
    { key: "status", header: "Status", render: (e) => <StatusChip status={e.status} /> },
    {
      key: "lessons",
      header: "",
      align: "right",
      render: (e) => (
        <IconButton size="small" aria-label="View lessons" onClick={() => setLessonsFor(e)}>
          <MenuBookOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  const enrollmentsQuery = useQuery({
    queryKey: ["my-enrollments", accessToken],
    queryFn: () => myEnrollments(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Enrollments
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Every section you&apos;re enrolled in, active or past.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={enrollmentsQuery.data}
          rowKey={(e) => e.id}
          isLoading={enrollmentsQuery.isPending}
          error={enrollmentsQuery.error as Error | null}
          onRetry={() => enrollmentsQuery.refetch()}
          emptyMessage="No enrollments yet."
        />
      </GlassCard>

      {lessonsFor ? (
        <LessonViewerDialog
          sectionId={lessonsFor.section_id}
          sectionLabel={`${lessonsFor.course_code} ${lessonsFor.section_code}`}
          onClose={() => setLessonsFor(null)}
        />
      ) : null}
    </Stack>
  );
}
