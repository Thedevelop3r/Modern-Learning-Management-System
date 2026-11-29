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
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { RubricFormDialog, RubricScoreDialog } from "@/components/grading/RubricDialogs";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myDashboard } from "@/lib/api/dashboard";
import { deleteRubric, getRubric } from "@/lib/api/rubrics";
import { gradeSubmission, listSubmissions } from "@/lib/api/submissions";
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
            <Button size="small" onClick={() => setRubricFormOpen(true)}>
              Add rubric
            </Button>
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
