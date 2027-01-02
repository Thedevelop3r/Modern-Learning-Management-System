"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import RecordingDialog from "@/components/live/RecordingDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myLiveSessions } from "@/lib/api/liveSessions";
import type { LiveSessionWithSection } from "@/lib/api/types";

export default function StudentLiveSessionsPage() {
  const { accessToken } = useAuth();
  const router = useRouter();
  const [recordingFor, setRecordingFor] = useState<LiveSessionWithSection | null>(null);

  const sessionsQuery = useQuery({
    queryKey: ["my-live-sessions", accessToken],
    queryFn: () => myLiveSessions(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<LiveSessionWithSection>[] = [
    { key: "title", header: "Title", render: (s) => s.title },
    { key: "course", header: "Course", render: (s) => `${s.course_code} — ${s.course_title}` },
    { key: "section", header: "Section", render: (s) => s.section_code },
    {
      key: "when",
      header: "When",
      render: (s) => `${new Date(s.starts_at).toLocaleString()} – ${new Date(s.ends_at).toLocaleTimeString()}`,
    },
    {
      key: "join",
      header: "",
      align: "right",
      render: (s) => (
        <Stack direction="row" spacing={1} justifyContent="flex-end">
          {s.recording_enabled ? (
            <Button size="small" variant="outlined" onClick={() => setRecordingFor(s)}>
              Recording
            </Button>
          ) : null}
          <Button size="small" variant="contained" onClick={() => router.push(`/live/${s.id}`)}>
            Join
          </Button>
        </Stack>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Live sessions
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Upcoming and in-progress classes for sections you&apos;re enrolled in. A Join button
          works from 10 minutes before the start time.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={sessionsQuery.data}
          rowKey={(s) => s.id}
          isLoading={sessionsQuery.isPending}
          error={sessionsQuery.error as Error | null}
          onRetry={() => sessionsQuery.refetch()}
          emptyMessage="No upcoming live sessions."
        />
      </GlassCard>

      {recordingFor ? (
        <RecordingDialog
          sessionId={recordingFor.id}
          sessionTitle={recordingFor.title}
          onClose={() => setRecordingFor(null)}
        />
      ) : null}
    </Stack>
  );
}
