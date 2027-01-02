"use client";

import { useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import LinearProgress from "@mui/material/LinearProgress";
import Stack from "@mui/material/Stack";
import Tab from "@mui/material/Tab";
import Tabs from "@mui/material/Tabs";
import Typography from "@mui/material/Typography";
import ArrowBackIcon from "@mui/icons-material/ArrowBack";
import AssignmentOutlinedIcon from "@mui/icons-material/AssignmentOutlined";
import LaunchOutlinedIcon from "@mui/icons-material/LaunchOutlined";
import PlayCircleOutlineIcon from "@mui/icons-material/PlayCircleOutline";
import VideocamOutlinedIcon from "@mui/icons-material/VideocamOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StudentAssignmentDialog from "@/components/assignments/StudentAssignmentDialog";
import RecordingDialog from "@/components/live/RecordingDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { myEnrollments } from "@/lib/api/enrollments";
import { completeLesson, listContent } from "@/lib/api/content";
import { myAssignments } from "@/lib/api/assignments";
import { listLiveSessions } from "@/lib/api/liveSessions";
import { launchLtiTool, listLtiTools, type LtiTool } from "@/lib/api/interoperability";
import { formatAssignmentScore } from "@/lib/format";
import type { LiveSession, MyAssignment } from "@/lib/api/types";

export default function StudentCourseWorkspacePage() {
  const params = useParams<{ sectionId: string }>();
  const sectionId = params?.sectionId ?? "";
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [tab, setTab] = useState<"lessons" | "assignments" | "live" | "tools">("lessons");
  const [selectedAssignment, setSelectedAssignment] = useState<MyAssignment | null>(null);
  const [recordingFor, setRecordingFor] = useState<LiveSession | null>(null);

  const enrollmentsQuery = useQuery({
    queryKey: ["my-enrollments", accessToken],
    queryFn: () => myEnrollments(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const section = (enrollmentsQuery.data ?? []).find((e) => e.section_id === sectionId);

  const contentQuery = useQuery({
    queryKey: ["section-content", sectionId, accessToken],
    queryFn: () => listContent(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken && !!sectionId,
  });

  const assignmentsQuery = useQuery({
    queryKey: ["my-assignments", accessToken],
    queryFn: () => myAssignments(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const liveSessionsQuery = useQuery({
    queryKey: ["section-live-sessions", sectionId, accessToken],
    queryFn: () => listLiveSessions(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken && !!sectionId,
  });

  const ltiToolsQuery = useQuery({
    queryKey: ["lti-tools", accessToken],
    queryFn: () => listLtiTools(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const completeMutation = useMutation({
    mutationFn: (lessonId: string) =>
      completeLesson(clientApiOrigin(), accessToken as string, lessonId),
    onSuccess: () => {
      showToast("Lesson marked complete.", "success");
      queryClient.invalidateQueries({ queryKey: ["section-content", sectionId] });
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not mark lesson complete.", "error");
    },
  });

  const launchMutation = useMutation({
    mutationFn: (toolId: string) => launchLtiTool(clientApiOrigin(), accessToken as string, toolId),
    onSuccess: (payload) => {
      const url = new URL(payload.oidc_login_url);
      url.searchParams.set("client_id", payload.client_id);
      url.searchParams.set("login_hint", payload.login_hint);
      url.searchParams.set("lti_message_hint", payload.lti_message_hint);
      url.searchParams.set("target_link_uri", payload.target_link_uri);
      url.searchParams.set("lti_deployment_id", payload.lti_deployment_id);
      window.open(url.toString(), "_blank", "noopener,noreferrer");
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not launch LTI tool.", "error");
    },
  });

  const modules = contentQuery.data ?? [];
  const allLessons = modules.flatMap((m) => m.lessons);
  const completedLessons = allLessons.filter((l) => l.completed).length;
  const progressPct =
    allLessons.length > 0 ? Math.round((completedLessons / allLessons.length) * 100) : 0;

  const sectionAssignments = (assignmentsQuery.data ?? []).filter(
    (a) => a.section_id === sectionId,
  );

  const assignmentColumns: DataTableColumn<MyAssignment>[] = [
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
          variant="outlined"
          startIcon={<AssignmentOutlinedIcon />}
          onClick={() => setSelectedAssignment(a)}
        >
          {a.score !== null ? "Feedback" : a.submitted ? "View / Resubmit" : "Submit"}
        </Button>
      ),
    },
  ];

  const liveColumns: DataTableColumn<LiveSession>[] = [
    { key: "title", header: "Session", render: (s) => s.title },
    { key: "starts", header: "Starts", render: (s) => s.starts_at.slice(0, 16).replace("T", " ") },
    { key: "ends", header: "Ends", render: (s) => s.ends_at.slice(0, 16).replace("T", " ") },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (s) => (
        <Stack direction="row" spacing={1} justifyContent="flex-end">
          <Button
            component={Link}
            href={`/live/${s.id}`}
            size="small"
            variant="contained"
            startIcon={<VideocamOutlinedIcon />}
          >
            Join
          </Button>
          {s.recording_enabled ? (
            <Button
              size="small"
              variant="outlined"
              startIcon={<PlayCircleOutlineIcon />}
              onClick={() => setRecordingFor(s)}
            >
              Recording
            </Button>
          ) : null}
        </Stack>
      ),
    },
  ];

  const toolColumns: DataTableColumn<LtiTool>[] = [
    { key: "name", header: "External tool", render: (t) => t.name },
    { key: "launch", header: "Endpoint", render: (t) => t.launch_url },
    {
      key: "action",
      header: "",
      align: "right",
      render: (t) => (
        <Button
          size="small"
          variant="outlined"
          endIcon={<LaunchOutlinedIcon />}
          disabled={launchMutation.isPending}
          onClick={() => launchMutation.mutate(t.id)}
        >
          Launch
        </Button>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack spacing={1}>
        <Button
          component={Link}
          href="/students/enrollments"
          size="small"
          startIcon={<ArrowBackIcon />}
          sx={{ alignSelf: "flex-start" }}
        >
          Back to enrollments
        </Button>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          {section
            ? `${section.course_code} — ${section.course_title}`
            : "Course workspace"}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {section ? `Section ${section.section_code} · ${section.term_name}` : "Course materials, assignments, live classes, and tools."}
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Stack spacing={1}>
          <Stack direction="row" justifyContent="space-between" alignItems="center">
            <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
              Lesson completion progress
            </Typography>
            <Chip
              size="small"
              color={progressPct === 100 && allLessons.length > 0 ? "success" : "primary"}
              variant="outlined"
              label={`${completedLessons} / ${allLessons.length} lessons (${progressPct}%)`}
            />
          </Stack>
          <LinearProgress
            variant="determinate"
            value={progressPct}
            sx={{ height: 8, borderRadius: 4 }}
          />
        </Stack>
      </GlassCard>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Tabs value={tab} onChange={(_, v) => setTab(v)} sx={{ mb: 2.5 }}>
          <Tab label={`Lessons (${allLessons.length})`} value="lessons" />
          <Tab label={`Assignments (${sectionAssignments.length})`} value="assignments" />
          <Tab label={`Live & Recordings (${liveSessionsQuery.data?.length ?? 0})`} value="live" />
          <Tab label={`External Tools (${ltiToolsQuery.data?.length ?? 0})`} value="tools" />
        </Tabs>

        {tab === "lessons" ? (
          contentQuery.isPending ? (
            <Box sx={{ display: "grid", placeItems: "center", py: 4 }}>
              <CircularProgress size={24} />
            </Box>
          ) : modules.length === 0 ? (
            <Typography variant="body2" color="text.secondary">
              No course modules published yet.
            </Typography>
          ) : (
            <Stack spacing={2.5}>
              {modules.map((mod) => (
                <Box key={mod.id}>
                  <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 1 }}>
                    {mod.title}
                  </Typography>
                  <Stack spacing={1}>
                    {mod.lessons.map((lesson) => (
                      <Stack
                        key={lesson.id}
                        direction={{ xs: "column", sm: "row" }}
                        spacing={1.5}
                        alignItems={{ xs: "flex-start", sm: "center" }}
                        justifyContent="space-between"
                        sx={{
                          p: 1.5,
                          borderRadius: 1.5,
                          border: "1px solid",
                          borderColor: "divider",
                        }}
                      >
                        <Stack direction="row" spacing={1} alignItems="center">
                          <Checkbox
                            size="small"
                            checked={lesson.completed}
                            disabled={lesson.completed || completeMutation.isPending}
                            onChange={() => completeMutation.mutate(lesson.id)}
                          />
                          <Box>
                            <Typography variant="body2" sx={{ fontWeight: 600 }}>
                              {lesson.title}
                            </Typography>
                            <Typography variant="caption" color="text.secondary">
                              {lesson.kind}
                              {lesson.file_name ? ` · ${lesson.file_name}` : ""}
                              {lesson.completed ? " · Completed" : ""}
                            </Typography>
                            {lesson.body ? (
                              <Typography
                                variant="body2"
                                color="text.secondary"
                                sx={{ mt: 0.5, whiteSpace: "pre-line" }}
                              >
                                {lesson.body}
                              </Typography>
                            ) : null}
                          </Box>
                        </Stack>
                      </Stack>
                    ))}
                  </Stack>
                </Box>
              ))}
            </Stack>
          )
        ) : tab === "assignments" ? (
          <DataTable
            columns={assignmentColumns}
            rows={sectionAssignments}
            rowKey={(a) => a.id}
            isLoading={assignmentsQuery.isPending}
            error={assignmentsQuery.error as Error | null}
            onRetry={() => assignmentsQuery.refetch()}
            emptyMessage="No assignments published in this section yet."
          />
        ) : tab === "live" ? (
          <DataTable
            columns={liveColumns}
            rows={liveSessionsQuery.data}
            rowKey={(s) => s.id}
            isLoading={liveSessionsQuery.isPending}
            error={liveSessionsQuery.error as Error | null}
            onRetry={() => liveSessionsQuery.refetch()}
            emptyMessage="No live classes scheduled for this section."
          />
        ) : (
          <DataTable
            columns={toolColumns}
            rows={ltiToolsQuery.data}
            rowKey={(t) => t.id}
            isLoading={ltiToolsQuery.isPending}
            error={ltiToolsQuery.error as Error | null}
            onRetry={() => ltiToolsQuery.refetch()}
            emptyMessage="No LTI 1.3 external tools configured."
          />
        )}
      </GlassCard>

      {selectedAssignment ? (
        <StudentAssignmentDialog
          assignment={selectedAssignment}
          onClose={() => setSelectedAssignment(null)}
        />
      ) : null}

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
