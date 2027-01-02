"use client";

import { useState } from "react";
import Link from "next/link";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import IconButton from "@mui/material/IconButton";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import MenuBookOutlinedIcon from "@mui/icons-material/MenuBookOutlined";
import RemoveCircleOutlineIcon from "@mui/icons-material/RemoveCircleOutline";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import LessonViewerDialog from "@/components/content/LessonViewerDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import {
  createEnrollmentRequest,
  listAvailableSections,
  myEnrollmentRequests,
  myEnrollments,
  type AvailableSection,
  type StudentEnrollmentRequest,
} from "@/lib/api/enrollments";
import type { EnrollmentWithSection } from "@/lib/api/types";

function RequestReasonDialog({
  kind,
  sectionLabel,
  sectionId,
  onClose,
}: {
  kind: "add" | "drop";
  sectionLabel: string;
  sectionId: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [reason, setReason] = useState("");

  const mutation = useMutation({
    mutationFn: () =>
      createEnrollmentRequest(clientApiOrigin(), accessToken as string, {
        kind,
        section_id: sectionId,
        reason: reason.trim(),
      }),
    onSuccess: () => {
      showToast(
        kind === "add"
          ? "Course add request submitted for approval."
          : "Course drop request submitted for approval.",
        "success",
      );
      queryClient.invalidateQueries({ queryKey: ["my-enrollment-requests"] });
      onClose();
    },
    onError: (err) => {
      showToast(err instanceof ApiError ? err.message : "Could not submit request.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>
        {kind === "add" ? "Request to add" : "Request to drop"} — {sectionLabel}
      </DialogTitle>
      <DialogContent>
        <TextField
          label="Reason"
          multiline
          minRows={3}
          fullWidth
          autoFocus
          sx={{ mt: 1 }}
          placeholder={
            kind === "add"
              ? "e.g. Fulfilling elective credit requirement"
              : "e.g. Schedule conflict with lab section"
          }
          value={reason}
          onChange={(e) => setReason(e.target.value)}
        />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          disabled={!reason.trim() || mutation.isPending}
          onClick={() => mutation.mutate()}
        >
          Submit request
        </Button>
      </DialogActions>
    </Dialog>
  );
}

export default function StudentEnrollmentsPage() {
  const { accessToken } = useAuth();
  const [lessonsFor, setLessonsFor] = useState<EnrollmentWithSection | null>(null);
  const [browseOpen, setBrowseOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [pendingRequest, setPendingRequest] = useState<{
    kind: "add" | "drop";
    sectionId: string;
    sectionLabel: string;
  } | null>(null);

  const enrollmentsQuery = useQuery({
    queryKey: ["my-enrollments", accessToken],
    queryFn: () => myEnrollments(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const requestsQuery = useQuery({
    queryKey: ["my-enrollment-requests", accessToken],
    queryFn: () => myEnrollmentRequests(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const availableQuery = useQuery({
    queryKey: ["available-sections", accessToken],
    queryFn: () => listAvailableSections(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken && browseOpen,
  });

  const enrolledSectionIds = new Set(
    (enrollmentsQuery.data ?? [])
      .filter((e) => e.status === "enrolled" || e.status === "active")
      .map((e) => e.section_id),
  );

  const filteredAvailable = (availableQuery.data ?? []).filter((s) => {
    const q = search.trim().toLowerCase();
    if (!q) return true;
    return (
      s.course_code.toLowerCase().includes(q) ||
      s.course_title.toLowerCase().includes(q) ||
      s.section_code.toLowerCase().includes(q)
    );
  });

  const columns: DataTableColumn<EnrollmentWithSection>[] = [
    { key: "course", header: "Course", render: (e) => `${e.course_code} — ${e.course_title}` },
    { key: "section", header: "Section", render: (e) => e.section_code },
    { key: "term", header: "Term", render: (e) => e.term_name },
    { key: "status", header: "Status", render: (e) => <StatusChip status={e.status} /> },
    {
      key: "actions",
      header: "",
      align: "right",
      render: (e) => (
        <Stack direction="row" spacing={0.5} justifyContent="flex-end">
          <Button
            component={Link}
            href={`/students/courses/${e.section_id}`}
            size="small"
            variant="outlined"
          >
            Open course
          </Button>
          <IconButton size="small" aria-label="View lessons" onClick={() => setLessonsFor(e)}>
            <MenuBookOutlinedIcon fontSize="small" />
          </IconButton>
          {e.status === "enrolled" || e.status === "active" ? (
            <Button
              size="small"
              color="warning"
              startIcon={<RemoveCircleOutlineIcon />}
              onClick={() =>
                setPendingRequest({
                  kind: "drop",
                  sectionId: e.section_id,
                  sectionLabel: `${e.course_code} ${e.section_code}`,
                })
              }
            >
              Drop
            </Button>
          ) : null}
        </Stack>
      ),
    },
  ];

  const availableColumns: DataTableColumn<AvailableSection>[] = [
    { key: "course", header: "Course", render: (s) => `${s.course_code} — ${s.course_title}` },
    { key: "section", header: "Section", render: (s) => s.section_code },
    { key: "term", header: "Term", render: (s) => s.term_name },
    {
      key: "seats",
      header: "Seats",
      render: (s) =>
        s.capacity !== null ? `${s.enrolled_count} / ${s.capacity}` : `${s.enrolled_count} enrolled`,
    },
    {
      key: "action",
      header: "",
      align: "right",
      render: (s) => {
        const alreadyEnrolled = enrolledSectionIds.has(s.section_id);
        const isFull = s.capacity !== null && s.enrolled_count >= s.capacity;
        return alreadyEnrolled ? (
          <Chip size="small" label="Enrolled" color="success" variant="outlined" />
        ) : (
          <Button
            size="small"
            variant="outlined"
            disabled={isFull}
            onClick={() =>
              setPendingRequest({
                kind: "add",
                sectionId: s.section_id,
                sectionLabel: `${s.course_code} ${s.section_code}`,
              })
            }
          >
            {isFull ? "Full" : "Request add"}
          </Button>
        );
      },
    },
  ];

  const requestColumns: DataTableColumn<StudentEnrollmentRequest>[] = [
    {
      key: "kind",
      header: "Type",
      render: (r) => (
        <Chip
          size="small"
          label={r.kind === "add" ? "Add" : "Drop"}
          color={r.kind === "add" ? "primary" : "warning"}
          variant="outlined"
        />
      ),
    },
    {
      key: "course",
      header: "Section",
      render: (r) => `${r.course_code} ${r.section_code} (${r.term_name})`,
    },
    { key: "reason", header: "Reason", render: (r) => r.reason },
    { key: "state", header: "Status", render: (r) => <StatusChip status={r.state} /> },
    { key: "note", header: "Review note", render: (r) => r.review_note ?? "—" },
  ];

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
            Enrollments &amp; course registration
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Manage your enrolled sections, browse open courses, and track add/drop requests.
          </Typography>
        </Stack>
        <Button
          variant="contained"
          startIcon={<AddOutlinedIcon />}
          onClick={() => setBrowseOpen(true)}
        >
          Browse &amp; register
        </Button>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          My sections
        </Typography>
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

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 2 }}>
          My add / drop requests
        </Typography>
        <DataTable
          columns={requestColumns}
          rows={requestsQuery.data}
          rowKey={(r) => r.id}
          isLoading={requestsQuery.isPending}
          error={requestsQuery.error as Error | null}
          onRetry={() => requestsQuery.refetch()}
          emptyMessage="No add or drop requests submitted yet."
        />
      </GlassCard>

      <Dialog open={browseOpen} onClose={() => setBrowseOpen(false)} fullWidth maxWidth="md">
        <DialogTitle>Browse available course sections</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              size="small"
              placeholder="Filter by course code, title, or section…"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              fullWidth
            />
            <DataTable
              columns={availableColumns}
              rows={availableQuery.data ? filteredAvailable : undefined}
              rowKey={(s) => s.section_id}
              isLoading={availableQuery.isPending}
              error={availableQuery.error as Error | null}
              onRetry={() => availableQuery.refetch()}
              emptyMessage="No open sections available right now."
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setBrowseOpen(false)}>Close</Button>
        </DialogActions>
      </Dialog>

      {pendingRequest ? (
        <RequestReasonDialog
          kind={pendingRequest.kind}
          sectionId={pendingRequest.sectionId}
          sectionLabel={pendingRequest.sectionLabel}
          onClose={() => setPendingRequest(null)}
        />
      ) : null}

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
