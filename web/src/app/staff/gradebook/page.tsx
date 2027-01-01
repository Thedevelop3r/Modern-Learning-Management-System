"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import Chip from "@mui/material/Chip";
import Alert from "@mui/material/Alert";
import UploadFileOutlinedIcon from "@mui/icons-material/UploadFileOutlined";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { RubricFormDialog, RubricScoreDialog } from "@/components/grading/RubricDialogs";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myDashboard } from "@/lib/api/dashboard";
import { deleteRubric, getRubric } from "@/lib/api/rubrics";
import {
  gradeSubmission,
  importGradesCsv,
  listSubmissions,
  type GradeImportReport,
} from "@/lib/api/submissions";
import { ApiError } from "@/lib/api/http";
import type { PendingGrading, Submission } from "@/lib/api/types";

const columns: DataTableColumn<PendingGrading & { onGrade: () => void }>[] = [
  { key: "assignment", header: "Assignment", render: (a) => a.title },
  { key: "course", header: "Course", render: (a) => `${a.course_code} (${a.section_code})` },
  { key: "pending", header: "Ungraded", align: "right", render: (a) => a.pending },
  {
    key: "action",
    header: "",
    align: "right",
    render: (a) => (
      <Button size="small" onClick={a.onGrade}>
        Grade
      </Button>
    ),
  },
];

function GradeImportDialog({
  assignment,
  onClose,
}: {
  assignment: PendingGrading;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [csv, setCsv] = useState("student_id,score,feedback\n");
  const [report, setReport] = useState<GradeImportReport | null>(null);

  const previewMutation = useMutation({
    mutationFn: () =>
      importGradesCsv(clientApiOrigin(), accessToken as string, assignment.assignment_id, csv, true),
    onSuccess: (data) => setReport(data),
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not preview CSV.", "error");
    },
  });

  const commitMutation = useMutation({
    mutationFn: () =>
      importGradesCsv(
        clientApiOrigin(),
        accessToken as string,
        assignment.assignment_id,
        csv,
        false,
      ),
    onSuccess: (data) => {
      setReport(data);
      if (data.applied) {
        showToast(`Imported ${data.valid_count} grade(s).`, "success");
        queryClient.invalidateQueries({ queryKey: ["submissions", assignment.assignment_id] });
        queryClient.invalidateQueries({ queryKey: ["my-dashboard"] });
        onClose();
      }
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not import grades.", "error");
    },
  });

  async function handleFileChange(event: React.ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (!file) return;
    const text = await file.text();
    setCsv(text);
    setReport(null);
  }

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="md">
      <DialogTitle>Import grades from CSV — {assignment.title}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <Typography variant="body2" color="text.secondary">
            Upload or paste CSV with columns <code>student_id</code>, <code>score</code>, and
            optional <code>feedback</code>. Preview first to catch any row errors before saving.
          </Typography>
          <Stack direction="row" spacing={1} alignItems="center">
            <Button component="label" size="small" variant="outlined" startIcon={<UploadFileOutlinedIcon />}>
              Choose CSV file
              <input type="file" accept=".csv,text/csv" hidden onChange={handleFileChange} />
            </Button>
          </Stack>
          <TextField
            label="CSV content"
            multiline
            minRows={5}
            maxRows={10}
            value={csv}
            onChange={(e) => {
              setCsv(e.target.value);
              setReport(null);
            }}
            fullWidth
            size="small"
          />
          {report ? (
            <Stack spacing={1.5}>
              <Alert severity={report.error_count === 0 ? "success" : "warning"}>
                {report.valid_count} valid row(s), {report.error_count} error(s).
                {report.error_count > 0 ? " Fix the highlighted rows before committing." : " Ready to commit."}
              </Alert>
              <Table size="small">
                <TableHead>
                  <TableRow>
                    <TableCell>Line</TableCell>
                    <TableCell>Student ID</TableCell>
                    <TableCell>Name</TableCell>
                    <TableCell align="right">Score</TableCell>
                    <TableCell>Status</TableCell>
                  </TableRow>
                </TableHead>
                <TableBody>
                  {report.rows.map((row) => (
                    <TableRow key={`${row.line}-${row.student_id}`}>
                      <TableCell>{row.line}</TableCell>
                      <TableCell>{row.student_id || "—"}</TableCell>
                      <TableCell>{row.display_name ?? "—"}</TableCell>
                      <TableCell align="right">{row.score ?? "—"}</TableCell>
                      <TableCell>
                        {row.error ? (
                          <Typography variant="caption" color="error">
                            {row.error}
                          </Typography>
                        ) : (
                          <Chip size="small" label="Valid" color="success" />
                        )}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </Stack>
          ) : null}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="outlined"
          disabled={!csv.trim() || previewMutation.isPending || commitMutation.isPending}
          onClick={() => previewMutation.mutate()}
        >
          {previewMutation.isPending ? "Previewing…" : "Preview"}
        </Button>
        <Button
          variant="contained"
          disabled={
            !report ||
            report.error_count > 0 ||
            report.valid_count === 0 ||
            commitMutation.isPending
          }
          onClick={() => commitMutation.mutate()}
        >
          {commitMutation.isPending ? "Importing…" : "Commit grades"}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function GradingDialog({
  assignment,
  onClose,
}: {
  assignment: PendingGrading;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [scores, setScores] = useState<Record<string, string>>({});
  const [rubricFormOpen, setRubricFormOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [scoringSubmission, setScoringSubmission] = useState<Submission | null>(null);

  const submissionsQuery = useQuery({
    queryKey: ["submissions", assignment.assignment_id, accessToken],
    queryFn: () => listSubmissions(clientApiOrigin(), accessToken as string, assignment.assignment_id),
    enabled: !!accessToken,
  });

  const rubricQuery = useQuery({
    queryKey: ["rubric", assignment.assignment_id, accessToken],
    queryFn: () => getRubric(clientApiOrigin(), accessToken as string, assignment.assignment_id),
    enabled: !!accessToken,
  });
  const rubric = rubricQuery.data ?? null;

  const gradeMutation = useMutation({
    mutationFn: ({ submissionId, score }: { submissionId: string; score: number }) =>
      gradeSubmission(clientApiOrigin(), accessToken as string, submissionId, { score }),
    onSuccess: () => {
      showToast("Grade saved.", "success");
      queryClient.invalidateQueries({ queryKey: ["submissions", assignment.assignment_id] });
      queryClient.invalidateQueries({ queryKey: ["my-dashboard"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save this grade.", "error");
    },
  });

  const deleteRubricMutation = useMutation({
    mutationFn: () => deleteRubric(clientApiOrigin(), accessToken as string, assignment.assignment_id),
    onSuccess: () => {
      showToast("Rubric removed.", "success");
      queryClient.invalidateQueries({ queryKey: ["rubric", assignment.assignment_id] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not remove this rubric.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>
        {assignment.title}
        <Typography variant="body2" color="text.secondary">
          {assignment.course_code} ({assignment.section_code})
        </Typography>
      </DialogTitle>
      <DialogContent>
        <Stack direction="row" spacing={1} justifyContent="flex-end" sx={{ mb: 1 }}>
          {rubric ? (
            <>
              <Chip size="small" label={rubric.title} variant="outlined" />
              <Button size="small" onClick={() => setRubricFormOpen(true)}>
                Edit rubric
              </Button>
              <Button
                size="small"
                color="error"
                disabled={deleteRubricMutation.isPending}
                onClick={() => deleteRubricMutation.mutate()}
              >
                Remove rubric
              </Button>
            </>
          ) : (
            <>
              <Button
                size="small"
                variant="outlined"
                startIcon={<UploadFileOutlinedIcon />}
                onClick={() => setImportOpen(true)}
              >
                Import CSV
              </Button>
              <Button size="small" onClick={() => setRubricFormOpen(true)}>
                Add rubric
              </Button>
            </>
          )}
        </Stack>
        {submissionsQuery.isPending || rubricQuery.isPending ? (
          <Typography variant="body2" color="text.secondary">
            Loading submissions…
          </Typography>
        ) : submissionsQuery.error ? (
          <Typography variant="body2" color="error">
            {(submissionsQuery.error as Error).message}
          </Typography>
        ) : (
          <Table size="small">
            <TableHead>
              <TableRow>
                <TableCell>Student</TableCell>
                <TableCell>Submitted</TableCell>
                <TableCell align="right">Score</TableCell>
                <TableCell align="right" />
              </TableRow>
            </TableHead>
            <TableBody>
              {submissionsQuery.data?.map((submission) => {
                const draft = scores[submission.id] ?? submission.score?.toString() ?? "";
                return (
                  <TableRow key={submission.id}>
                    <TableCell>{submission.display_name}</TableCell>
                    <TableCell>
                      {submission.submitted_at.slice(0, 10)}
                      {submission.late ? <Chip size="small" label="Late" color="warning" sx={{ ml: 1 }} /> : null}
                    </TableCell>
                    {rubric ? (
                      <>
                        <TableCell align="right">{submission.score ?? "—"}</TableCell>
                        <TableCell align="right">
                          <Button size="small" onClick={() => setScoringSubmission(submission)}>
                            Grade with rubric
                          </Button>
                        </TableCell>
                      </>
                    ) : (
                      <>
                        <TableCell align="right">
                          <TextField
                            size="small"
                            type="number"
                            value={draft}
                            onChange={(e) =>
                              setScores((s) => ({ ...s, [submission.id]: e.target.value }))
                            }
                            slotProps={{
                              htmlInput: { "aria-label": `Score for ${submission.display_name}` },
                            }}
                            sx={{ width: 90 }}
                          />
                        </TableCell>
                        <TableCell align="right">
                          <Button
                            size="small"
                            disabled={draft === "" || gradeMutation.isPending}
                            onClick={() =>
                              gradeMutation.mutate({ submissionId: submission.id, score: Number(draft) })
                            }
                          >
                            Save
                          </Button>
                        </TableCell>
                      </>
                    )}
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>

      {rubricFormOpen ? (
        <RubricFormDialog
          assignmentId={assignment.assignment_id}
          existingRubric={rubric}
          onClose={() => setRubricFormOpen(false)}
        />
      ) : null}

      {importOpen ? (
        <GradeImportDialog assignment={assignment} onClose={() => setImportOpen(false)} />
      ) : null}

      {scoringSubmission && rubric ? (
        <RubricScoreDialog
          rubric={rubric}
          submission={scoringSubmission}
          onClose={() => setScoringSubmission(null)}
        />
      ) : null}
    </Dialog>
  );
}

export default function StaffGradebookPage() {
  const { accessToken } = useAuth();
  const [grading, setGrading] = useState<PendingGrading | null>(null);

  const dashboardQuery = useQuery({
    queryKey: ["my-dashboard", accessToken],
    queryFn: () => myDashboard(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const rows = dashboardQuery.data?.pending_grading.map((a) => ({
    ...a,
    onGrade: () => setGrading(a),
  }));

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Gradebook
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Assignments in your sections with at least one ungraded submission.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={rows}
          rowKey={(a) => a.assignment_id}
          isLoading={dashboardQuery.isPending}
          error={dashboardQuery.error as Error | null}
          onRetry={() => dashboardQuery.refetch()}
          emptyMessage="Nothing waiting to be graded."
        />
      </GlassCard>

      {grading ? <GradingDialog assignment={grading} onClose={() => setGrading(null)} /> : null}
    </Stack>
  );
}
