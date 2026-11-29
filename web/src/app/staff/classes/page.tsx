"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import IconButton from "@mui/material/IconButton";
import MenuBookOutlinedIcon from "@mui/icons-material/MenuBookOutlined";
import QuizOutlinedIcon from "@mui/icons-material/QuizOutlined";
import QrCode2OutlinedIcon from "@mui/icons-material/QrCode2Outlined";
import WarningAmberOutlinedIcon from "@mui/icons-material/WarningAmberOutlined";
import VideocamOutlinedIcon from "@mui/icons-material/VideocamOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import ContentManagerDialog from "@/components/content/ContentManagerDialog";
import QuizzesManagerDialog from "@/components/quizzes/QuizzesManagerDialog";
import CheckinSessionDialog from "@/components/attendance/CheckinSessionDialog";
import AtRiskDialog from "@/components/analytics/AtRiskDialog";
import LiveSessionsDialog from "@/components/live/LiveSessionsDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myDashboard } from "@/lib/api/dashboard";
import type { UpcomingClass } from "@/lib/api/types";

export default function StaffClassesPage() {
  const { accessToken } = useAuth();
  const [contentFor, setContentFor] = useState<UpcomingClass | null>(null);
  const [quizzesFor, setQuizzesFor] = useState<UpcomingClass | null>(null);
  const [checkinFor, setCheckinFor] = useState<UpcomingClass | null>(null);
  const [atRiskFor, setAtRiskFor] = useState<UpcomingClass | null>(null);
  const [liveSessionsFor, setLiveSessionsFor] = useState<UpcomingClass | null>(null);

  const columns: DataTableColumn<UpcomingClass>[] = [
    { key: "course", header: "Course", render: (c) => `${c.course_code} — ${c.course_title}` },
    { key: "section", header: "Section", render: (c) => c.section_code },
    { key: "date", header: "Next", render: (c) => `${c.next_date} · ${c.starts_at}–${c.ends_at}` },
    { key: "location", header: "Location", render: (c) => c.location ?? "—" },
    {
      key: "content",
      header: "",
      align: "right",
      render: (c) => (
        <IconButton size="small" aria-label="Manage content" onClick={() => setContentFor(c)}>
          <MenuBookOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
    {
      key: "quizzes",
      header: "",
      align: "right",
      render: (c) => (
        <IconButton size="small" aria-label="Manage quizzes" onClick={() => setQuizzesFor(c)}>
          <QuizOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
    {
      key: "checkin",
      header: "",
      align: "right",
      render: (c) => (
        <IconButton size="small" aria-label="Check-in" onClick={() => setCheckinFor(c)}>
          <QrCode2OutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
    {
      key: "at-risk",
      header: "",
      align: "right",
      render: (c) => (
        <IconButton size="small" aria-label="At-risk students" onClick={() => setAtRiskFor(c)}>
          <WarningAmberOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
    {
      key: "live-sessions",
      header: "",
      align: "right",
      render: (c) => (
        <IconButton size="small" aria-label="Live sessions" onClick={() => setLiveSessionsFor(c)}>
          <VideocamOutlinedIcon fontSize="small" />
        </IconButton>
      ),
    },
  ];

  const dashboardQuery = useQuery({
    queryKey: ["my-dashboard", accessToken],
    queryFn: () => myDashboard(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Classes
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Your next few teaching periods, soonest first.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={dashboardQuery.data?.upcoming_classes}
          rowKey={(c) => `${c.section_id}-${c.next_date}-${c.starts_at}`}
          isLoading={dashboardQuery.isPending}
          error={dashboardQuery.error as Error | null}
          onRetry={() => dashboardQuery.refetch()}
          emptyMessage="No upcoming classes on your timetable."
        />
      </GlassCard>

      {contentFor ? (
        <ContentManagerDialog
          sectionId={contentFor.section_id}
          sectionLabel={`${contentFor.course_code} ${contentFor.section_code}`}
          onClose={() => setContentFor(null)}
        />
      ) : null}

      {quizzesFor ? (
        <QuizzesManagerDialog
          sectionId={quizzesFor.section_id}
          sectionLabel={`${quizzesFor.course_code} ${quizzesFor.section_code}`}
          onClose={() => setQuizzesFor(null)}
        />
      ) : null}

      {checkinFor ? (
        <CheckinSessionDialog
          sectionId={checkinFor.section_id}
          sectionLabel={`${checkinFor.course_code} ${checkinFor.section_code}`}
          onClose={() => setCheckinFor(null)}
        />
      ) : null}

      {atRiskFor ? (
        <AtRiskDialog
          sectionId={atRiskFor.section_id}
          sectionLabel={`${atRiskFor.course_code} ${atRiskFor.section_code}`}
          onClose={() => setAtRiskFor(null)}
        />
      ) : null}

      {liveSessionsFor ? (
        <LiveSessionsDialog
          sectionId={liveSessionsFor.section_id}
          sectionLabel={`${liveSessionsFor.course_code} ${liveSessionsFor.section_code}`}
          onClose={() => setLiveSessionsFor(null)}
        />
      ) : null}
    </Stack>
  );
}
