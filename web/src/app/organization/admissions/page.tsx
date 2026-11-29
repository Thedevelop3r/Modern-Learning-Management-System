"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Chip from "@mui/material/Chip";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Tabs from "@mui/material/Tabs";
import Tab from "@mui/material/Tab";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import Divider from "@mui/material/Divider";
import Checkbox from "@mui/material/Checkbox";
import FormControlLabel from "@mui/material/FormControlLabel";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import StatusChip from "@/components/ui/StatusChip";
import StatTile from "@/components/ui/StatTile";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  acceptApplication,
  admissionsFunnel,
  admissionsFunnelByProgram,
  getApplication,
  listApplications,
  meritList,
  recordEntranceTestScore,
  scheduleEntranceTest,
  updateApplicationStatus,
} from "@/lib/api/admissions";
import { listPrograms } from "@/lib/api/programs";
import { ApiError } from "@/lib/api/http";
import type {
  AdmittedStudent,
  ApplicationDetail,
  ApplicationSummary,
  MeritListEntry,
} from "@/lib/api/types";

const STATUS_OPTIONS = ["", "submitted", "under_review", "accepted", "rejected"];

function pct(rate: number | null): string {
  return rate == null ? "—" : `${Math.round(rate * 100)}%`;
}

function AcceptDialog({
  application,
  onClose,
  onAccepted,
}: {
  application: ApplicationDetail;
  onClose: () => void;
  onAccepted: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [sendCredentials, setSendCredentials] = useState(true);
  const [admitted, setAdmitted] = useState<AdmittedStudent | null>(null);

  const mutation = useMutation({
    mutationFn: () =>
      acceptApplication(clientApiOrigin(), accessToken as string, application.id, {
        send_credentials: sendCredentials,
      }),
    onSuccess: (result) => {
      setAdmitted(result);
      onAccepted();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not accept this application.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>
        {admitted ? "Application accepted" : `Accept ${application.first_name} ${application.last_name}?`}
      </DialogTitle>
      <DialogContent>
        {admitted ? (
          <Stack spacing={1.5} sx={{ mt: 1 }}>
            <Typography variant="body2">
              {admitted.student.display_name} is now a student
              {admitted.student.student_id ? ` (${admitted.student.student_id})` : ""}.
            </Typography>
            <Typography variant="body2" color="text.secondary">
              Temporary password — shown once, won&apos;t be shown again:
            </Typography>
            <TextField size="small" fullWidth value={admitted.temporary_password} InputProps={{ readOnly: true }} />
          </Stack>
        ) : (
          <Stack spacing={2} sx={{ mt: 1 }}>
            <Typography variant="body2" color="text.secondary">
              Creates a real student account from this application&apos;s details, the same way
              direct admission does. A minor without guardian details on file will be refused by
              the backend.
            </Typography>
            <FormControlLabel
              control={
                <Checkbox
                  checked={sendCredentials}
                  onChange={(e) => setSendCredentials(e.target.checked)}
                />
              }
              label="Send sign-in credentials to the applicant"
            />
          </Stack>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{admitted ? "Done" : "Cancel"}</Button>
        {!admitted ? (
          <Button variant="contained" disabled={mutation.isPending} onClick={() => mutation.mutate()}>
            Accept
          </Button>
        ) : null}
      </DialogActions>
    </Dialog>
  );
}

function EntranceTestDialog({
  application,
  onClose,
}: {
  application: ApplicationDetail;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [testDate, setTestDate] = useState(application.entrance_test_date ?? "");
  const [startsAt, setStartsAt] = useState(application.entrance_test_starts_at ?? "");
  const [endsAt, setEndsAt] = useState(application.entrance_test_ends_at ?? "");
  const [room, setRoom] = useState(application.entrance_test_room ?? "");

  const mutation = useMutation({
    mutationFn: () =>
      scheduleEntranceTest(clientApiOrigin(), accessToken as string, application.id, {
        test_date: testDate,
        starts_at: startsAt,
        ends_at: endsAt,
        room: room || undefined,
      }),
    onSuccess: () => {
      showToast("Entrance test scheduled.", "success");
      queryClient.invalidateQueries({ queryKey: ["application", application.id] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not schedule the test.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Schedule entrance test</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField
            label="Date"
            type="date"
            size="small"
            fullWidth
            value={testDate}
            onChange={(e) => setTestDate(e.target.value)}
            InputLabelProps={{ shrink: true }}
          />
          <Stack direction="row" spacing={2}>
            <TextField
              label="Starts at"
              type="time"
              size="small"
              fullWidth
              value={startsAt}
              onChange={(e) => setStartsAt(e.target.value)}
              InputLabelProps={{ shrink: true }}
            />
            <TextField
              label="Ends at"
              type="time"
              size="small"
              fullWidth
              value={endsAt}
              onChange={(e) => setEndsAt(e.target.value)}
              InputLabelProps={{ shrink: true }}
            />
          </Stack>
          <TextField label="Room" size="small" fullWidth value={room} onChange={(e) => setRoom(e.target.value)} />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          disabled={!testDate || !startsAt || !endsAt || mutation.isPending}
          onClick={() => mutation.mutate()}
        >
          Save
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function ApplicationDetailDialog({
  applicationId,
  onClose,
}: {
  applicationId: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [notes, setNotes] = useState("");
  const [score, setScore] = useState("");
  const [scheduling, setScheduling] = useState(false);
  const [accepting, setAccepting] = useState(false);

  const detailQuery = useQuery({
    queryKey: ["application", applicationId, accessToken],
    queryFn: () => getApplication(clientApiOrigin(), accessToken as string, applicationId),
    enabled: !!accessToken,
  });

  function refresh() {
    queryClient.invalidateQueries({ queryKey: ["application", applicationId] });
    queryClient.invalidateQueries({ queryKey: ["applications"] });
  }

  const statusMutation = useMutation({
    mutationFn: (status: "under_review" | "rejected") =>
      updateApplicationStatus(clientApiOrigin(), accessToken as string, applicationId, {
        status,
        notes: notes || undefined,
      }),
    onSuccess: refresh,
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not update this application.", "error");
    },
  });

  const scoreMutation = useMutation({
    mutationFn: () =>
      recordEntranceTestScore(clientApiOrigin(), accessToken as string, applicationId, {
        score: Number(score),
      }),
    onSuccess: () => {
      setScore("");
      refresh();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not record this score.", "error");
    },
  });

  const application = detailQuery.data;
  const decided = application
    ? application.status === "accepted" || application.status === "rejected" || application.status === "withdrawn"
    : false;

  return (
    <>
      <Dialog open={!scheduling && !accepting} onClose={onClose} fullWidth maxWidth="sm">
        <DialogTitle>
          {application ? `${application.first_name} ${application.last_name}` : "Application"}
        </DialogTitle>
        <DialogContent>
          {detailQuery.isPending ? (
            <Typography variant="body2" color="text.secondary" sx={{ py: 4 }}>
              Loading…
            </Typography>
          ) : !application ? (
            <Typography variant="body2" color="error" sx={{ py: 4 }}>
              Could not load this application.
            </Typography>
          ) : (
            <Stack spacing={3}>
              <Stack direction="row" justifyContent="space-between" alignItems="flex-start">
                <Stack spacing={0.5}>
                  <Typography variant="body2" color="text.secondary">
                    {application.program_name} ({application.program_code})
                  </Typography>
                  <Typography variant="body2" color="text.secondary">
                    {application.email} {application.phone ? `· ${application.phone}` : ""}
                  </Typography>
                  <Stack direction="row" spacing={0.75}>
                    <Chip size="small" variant="outlined" label={application.applicant_id ? "Portal account" : "Anonymous"} />
                    {application.uses_fake_email ? <Chip size="small" color="warning" variant="outlined" label="Fake email" /> : null}
                  </Stack>
                </Stack>
                <StatusChip status={application.status} />
              </Stack>

              {application.guardian_name ? (
                <Typography variant="body2" color="text.secondary">
                  Guardian: {application.guardian_name}
                  {application.guardian_email ? ` · ${application.guardian_email}` : ""}
                  {application.guardian_phone ? ` · ${application.guardian_phone}` : ""}
                </Typography>
              ) : null}

              <Divider />

              <Stack spacing={1}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  Entrance test
                </Typography>
                {application.entrance_test_date ? (
                  <Typography variant="body2" color="text.secondary">
                    {application.entrance_test_date} · {application.entrance_test_starts_at}–
                    {application.entrance_test_ends_at}
                    {application.entrance_test_room ? ` · ${application.entrance_test_room}` : ""}
                    {application.entrance_test_score != null
                      ? ` · Score: ${application.entrance_test_score}`
                      : ""}
                  </Typography>
                ) : (
                  <Typography variant="body2" color="text.secondary">
                    Not scheduled yet.
                  </Typography>
                )}
                <Stack direction="row" spacing={1.5} flexWrap="wrap">
                  {!decided ? (
                    <Button size="small" variant="outlined" onClick={() => setScheduling(true)}>
                      {application.entrance_test_date ? "Reschedule" : "Schedule"} test
                    </Button>
                  ) : null}
                  {application.entrance_test_date ? (
                    <Stack direction="row" spacing={1} alignItems="center">
                      <TextField
                        size="small"
                        label="Score"
                        type="number"
                        value={score}
                        onChange={(e) => setScore(e.target.value)}
                        sx={{ width: 120 }}
                      />
                      <Button
                        size="small"
                        disabled={!score || scoreMutation.isPending}
                        onClick={() => scoreMutation.mutate()}
                      >
                        Save score
                      </Button>
                    </Stack>
                  ) : null}
                </Stack>
              </Stack>

              <Divider />

              {application.answers.length > 0 ? (
                <Stack spacing={1}>
                  <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                    Answers
                  </Typography>
                  {application.answers.map((answer) => (
                    <Box key={answer.label}>
                      <Typography variant="caption" color="text.secondary">
                        {answer.label}
                      </Typography>
                      <Typography variant="body2" sx={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
                        {answer.value}
                      </Typography>
                    </Box>
                  ))}
                </Stack>
              ) : null}

              <Stack spacing={1}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  Documents
                </Typography>
                {application.documents.length === 0 ? (
                  <Typography variant="body2" color="text.secondary">
                    No documents attached.
                  </Typography>
                ) : (
                  application.documents.map((doc) => (
                    <Typography key={doc.id} variant="body2" color="text.secondary">
                      {doc.file_name} ({Math.round(doc.file_size / 1024)} KB)
                    </Typography>
                  ))
                )}
              </Stack>

              {application.review_notes ? (
                <Typography variant="body2" color="text.secondary">
                  Notes: {application.review_notes}
                </Typography>
              ) : null}

              {!decided ? (
                <>
                  <Divider />
                  <Stack spacing={1.5}>
                    <TextField
                      label="Review notes"
                      size="small"
                      fullWidth
                      multiline
                      minRows={2}
                      value={notes}
                      onChange={(e) => setNotes(e.target.value)}
                    />
                    <Stack direction="row" spacing={1.5} flexWrap="wrap">
                      {application.status === "submitted" ? (
                        <Button
                          variant="outlined"
                          disabled={statusMutation.isPending}
                          onClick={() => statusMutation.mutate("under_review")}
                        >
                          Move to under review
                        </Button>
                      ) : null}
                      <Button
                        color="error"
                        variant="outlined"
                        disabled={statusMutation.isPending}
                        onClick={() => statusMutation.mutate("rejected")}
                      >
                        Reject
                      </Button>
                      <Button variant="contained" onClick={() => setAccepting(true)}>
                        Accept
                      </Button>
                    </Stack>
                  </Stack>
                </>
              ) : null}
            </Stack>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={onClose}>Close</Button>
        </DialogActions>
      </Dialog>

      {scheduling && application ? (
        <EntranceTestDialog application={application} onClose={() => setScheduling(false)} />
      ) : null}

      {accepting && application ? (
        <AcceptDialog
          application={application}
          onClose={() => setAccepting(false)}
          onAccepted={refresh}
        />
      ) : null}
    </>
  );
}

function ApplicationsTab() {
  const { accessToken } = useAuth();
  const [status, setStatus] = useState("");
  const [viewing, setViewing] = useState<ApplicationSummary | null>(null);

  const applicationsQuery = useQuery({
    queryKey: ["applications", accessToken, status],
    queryFn: () =>
      listApplications(clientApiOrigin(), accessToken as string, { status: status || undefined }),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<ApplicationSummary>[] = [
    { key: "name", header: "Applicant", render: (a) => `${a.first_name} ${a.last_name}` },
    { key: "program", header: "Program", render: (a) => `${a.program_name} (${a.program_code})` },
    {
      key: "email",
      header: "Email",
      render: (a) => (
        <Stack direction="row" spacing={0.75} alignItems="center">
          <span>{a.email}</span>
          {a.uses_fake_email ? <Chip size="small" color="warning" variant="outlined" label="Fake" /> : null}
        </Stack>
      ),
    },
    { key: "status", header: "Status", render: (a) => <StatusChip status={a.status} /> },
    {
      key: "submitted_at",
      header: "Submitted",
      render: (a) => new Date(a.submitted_at).toLocaleDateString(),
    },
    {
      key: "view",
      header: "",
      align: "right",
      render: (a) => (
        <Button size="small" onClick={() => setViewing(a)}>
          Review
        </Button>
      ),
    },
  ];

  return (
    <Stack spacing={2}>
      <TextField
        select
        size="small"
        label="Status"
        value={status}
        onChange={(e) => setStatus(e.target.value)}
        sx={{ minWidth: 200 }}
      >
        {STATUS_OPTIONS.map((option) => (
          <MenuItem key={option} value={option}>
            {option === "" ? "All statuses" : option.replace("_", " ")}
          </MenuItem>
        ))}
      </TextField>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={applicationsQuery.data}
          rowKey={(a) => a.id}
          isLoading={applicationsQuery.isPending}
          error={applicationsQuery.error as Error | null}
          onRetry={() => applicationsQuery.refetch()}
          emptyMessage="No applications match this filter."
        />
      </GlassCard>

      {viewing ? (
        <ApplicationDetailDialog applicationId={viewing.id} onClose={() => setViewing(null)} />
      ) : null}
    </Stack>
  );
}

function MeritListTab() {
  const { accessToken } = useAuth();
  const [programId, setProgramId] = useState("");

  const programsQuery = useQuery({
    queryKey: ["programs", accessToken],
    queryFn: () => listPrograms(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const meritQuery = useQuery({
    queryKey: ["merit-list", accessToken, programId],
    queryFn: () => meritList(clientApiOrigin(), accessToken as string, programId),
    enabled: !!accessToken && !!programId,
  });

  const columns: DataTableColumn<MeritListEntry>[] = [
    { key: "rank", header: "Rank", render: (e) => `#${e.rank}` },
    { key: "name", header: "Applicant", render: (e) => `${e.first_name} ${e.last_name}` },
    { key: "score", header: "Score", render: (e) => e.entrance_test_score.toFixed(1) },
    { key: "status", header: "Status", render: (e) => <StatusChip status={e.status} /> },
  ];

  return (
    <Stack spacing={2}>
      <TextField
        select
        size="small"
        label="Program"
        value={programId}
        onChange={(e) => setProgramId(e.target.value)}
        sx={{ minWidth: 260 }}
        disabled={programsQuery.isPending}
      >
        {(programsQuery.data ?? []).map((program) => (
          <MenuItem key={program.id} value={program.id}>
            {program.name} ({program.code})
          </MenuItem>
        ))}
      </TextField>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={meritQuery.data}
          rowKey={(e) => e.application_id}
          isLoading={programId !== "" && meritQuery.isPending}
          error={meritQuery.error as Error | null}
          onRetry={() => meritQuery.refetch()}
          emptyMessage={programId ? "No scored applicants for this program yet." : "Pick a program to see its merit list."}
        />
      </GlassCard>
    </Stack>
  );
}

function FunnelTab() {
  const { accessToken } = useAuth();

  const funnelQuery = useQuery({
    queryKey: ["admissions-funnel", accessToken],
    queryFn: () => admissionsFunnel(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const byProgramQuery = useQuery({
    queryKey: ["admissions-funnel-by-program", accessToken],
    queryFn: () => admissionsFunnelByProgram(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const funnel = funnelQuery.data;

  return (
    <Stack spacing={3}>
      <Stack direction="row" spacing={2} flexWrap="wrap" useFlexGap>
        <Box sx={{ minWidth: 160 }}>
          <StatTile label="Total applications" value={funnel ? funnel.total.toLocaleString() : "—"} />
        </Box>
        <Box sx={{ minWidth: 160 }}>
          <StatTile label="Submitted" value={funnel ? funnel.submitted.toLocaleString() : "—"} />
        </Box>
        <Box sx={{ minWidth: 160 }}>
          <StatTile label="Under review" value={funnel ? funnel.under_review.toLocaleString() : "—"} />
        </Box>
        <Box sx={{ minWidth: 160 }}>
          <StatTile label="Accepted" value={funnel ? funnel.accepted.toLocaleString() : "—"} />
        </Box>
        <Box sx={{ minWidth: 160 }}>
          <StatTile label="Rejected" value={funnel ? funnel.rejected.toLocaleString() : "—"} />
        </Box>
        <Box sx={{ minWidth: 160 }}>
          <StatTile label="Conversion rate" value={funnel ? pct(funnel.conversion_rate) : "—"} />
        </Box>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1.5 }}>
          By program
        </Typography>
        <DataTable
          columns={[
            { key: "program", header: "Program", render: (p) => `${p.program_name} (${p.program_code})` },
            { key: "total", header: "Total", render: (p) => p.total },
            { key: "accepted", header: "Accepted", render: (p) => p.accepted },
            { key: "rejected", header: "Rejected", render: (p) => p.rejected },
            { key: "conversion", header: "Conversion", render: (p) => pct(p.conversion_rate) },
          ]}
          rows={byProgramQuery.data}
          rowKey={(p) => p.program_id}
          isLoading={byProgramQuery.isPending}
          error={byProgramQuery.error as Error | null}
          onRetry={() => byProgramQuery.refetch()}
          emptyMessage="No programs have received an application yet."
        />
      </GlassCard>
    </Stack>
  );
}

export default function OrganizationAdmissionsPage() {
  const [tab, setTab] = useState(0);

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Admissions
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Review applications, schedule entrance tests and track the funnel.
        </Typography>
      </Stack>

      <Tabs value={tab} onChange={(_, value) => setTab(value)}>
        <Tab label="Applications" />
        <Tab label="Merit list" />
        <Tab label="Funnel" />
      </Tabs>

      {tab === 0 ? <ApplicationsTab /> : null}
      {tab === 1 ? <MeritListTab /> : null}
      {tab === 2 ? <FunnelTab /> : null}
    </Stack>
  );
}
