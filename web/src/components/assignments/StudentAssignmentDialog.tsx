"use client";

import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Dialog from "@mui/material/Dialog";
import DialogActions from "@mui/material/DialogActions";
import DialogContent from "@mui/material/DialogContent";
import DialogTitle from "@mui/material/DialogTitle";
import Divider from "@mui/material/Divider";
import Stack from "@mui/material/Stack";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import UploadFileOutlinedIcon from "@mui/icons-material/UploadFileOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { ApiError } from "@/lib/api/http";
import { getMySubmission, putMySubmission } from "@/lib/api/assignments";
import { getRubric, getRubricScores } from "@/lib/api/rubrics";
import type { MyAssignment } from "@/lib/api/types";

export default function StudentAssignmentDialog({
  assignment,
  onClose,
}: {
  assignment: MyAssignment;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();

  const [textResponse, setTextResponse] = useState("");
  const [selectedFile, setSelectedFile] = useState<File | null>(null);

  const submissionQuery = useQuery({
    queryKey: ["my-submission", assignment.id, accessToken],
    queryFn: () => getMySubmission(clientApiOrigin(), accessToken as string, assignment.id),
    enabled: !!accessToken,
  });

  const rubricQuery = useQuery({
    queryKey: ["assignment-rubric", assignment.id, accessToken],
    queryFn: () => getRubric(clientApiOrigin(), accessToken as string, assignment.id),
    enabled: !!accessToken,
    retry: false,
  });

  const submission = submissionQuery.data;

  const rubricScoresQuery = useQuery({
    queryKey: ["submission-rubric-scores", submission?.id, accessToken],
    queryFn: () => getRubricScores(clientApiOrigin(), accessToken as string, submission!.id),
    enabled: !!accessToken && !!submission?.id,
    retry: false,
  });

  useEffect(() => {
    if (submission?.text_response) {
      setTextResponse(submission.text_response);
    }
  }, [submission?.text_response]);

  const submitMutation = useMutation({
    mutationFn: async () => {
      const created = await putMySubmission(
        clientApiOrigin(),
        accessToken as string,
        assignment.id,
        {
          text_response: textResponse.trim() || undefined,
          file_name: selectedFile?.name,
          content_type: selectedFile ? selectedFile.type || "application/octet-stream" : undefined,
          file_size: selectedFile?.size,
        },
      );
      if (selectedFile && created.upload_url) {
        const res = await fetch(created.upload_url, {
          method: "PUT",
          headers: { "Content-Type": selectedFile.type || "application/octet-stream" },
          body: selectedFile,
        });
        if (!res.ok) {
          throw new Error("Could not upload attachment file.");
        }
      }
      return created;
    },
    onSuccess: () => {
      showToast("Assignment submitted.", "success");
      setSelectedFile(null);
      queryClient.invalidateQueries({ queryKey: ["my-assignments"] });
      queryClient.invalidateQueries({ queryKey: ["my-submission", assignment.id] });
      onClose();
    },
    onError: (err) => {
      showToast(
        err instanceof ApiError || err instanceof Error
          ? err.message
          : "Could not submit assignment.",
        "error",
      );
    },
  });

  const pastDue = assignment.due_at ? new Date(assignment.due_at).getTime() < Date.now() : false;
  const blockedByDeadline = pastDue && !assignment.allow_late;

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="md">
      <DialogTitle>
        <Stack direction="row" spacing={1} alignItems="center" justifyContent="space-between">
          <span>{assignment.title}</span>
          <Chip
            size="small"
            label={`${assignment.course_code} · ${assignment.max_points} pts`}
            variant="outlined"
          />
        </Stack>
      </DialogTitle>
      <DialogContent>
        {submissionQuery.isPending ? (
          <Box sx={{ display: "grid", placeItems: "center", py: 4 }}>
            <CircularProgress size={24} />
          </Box>
        ) : (
          <Stack spacing={2.5} sx={{ mt: 1 }}>
            {assignment.instructions ? (
              <Box>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 0.5 }}>
                  Instructions
                </Typography>
                <Typography variant="body2" color="text.secondary" sx={{ whiteSpace: "pre-line" }}>
                  {assignment.instructions}
                </Typography>
              </Box>
            ) : null}

            <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
              <Chip
                size="small"
                variant="outlined"
                label={`Due: ${assignment.due_at ? assignment.due_at.slice(0, 16).replace("T", " ") : "No due date"}`}
              />
              {submission ? (
                <Chip
                  size="small"
                  color={submission.score !== null ? "success" : "info"}
                  label={
                    submission.score !== null
                      ? `Graded: ${submission.score} / ${assignment.max_points}`
                      : submission.late
                        ? "Submitted (late)"
                        : "Submitted"
                  }
                />
              ) : (
                <Chip size="small" color={pastDue ? "error" : "default"} label="Not submitted" />
              )}
            </Stack>

            {submission?.feedback ? (
              <Alert severity="info">
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  Instructor feedback
                </Typography>
                <Typography variant="body2" sx={{ whiteSpace: "pre-line" }}>
                  {submission.feedback}
                </Typography>
              </Alert>
            ) : null}

            {rubricScoresQuery.data && rubricScoresQuery.data.length > 0 ? (
              <Box>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1 }}>
                  Rubric breakdown
                </Typography>
                <Table size="small">
                  <TableHead>
                    <TableRow>
                      <TableCell>Criterion</TableCell>
                      <TableCell align="right">Points</TableCell>
                      <TableCell>Comment</TableCell>
                    </TableRow>
                  </TableHead>
                  <TableBody>
                    {rubricScoresQuery.data.map((row) => (
                      <TableRow key={row.criterion_id}>
                        <TableCell>{row.criterion_title}</TableCell>
                        <TableCell align="right">
                          {row.points} / {row.max_points}
                        </TableCell>
                        <TableCell>{row.comment ?? "—"}</TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </Box>
            ) : rubricQuery.data && rubricQuery.data.criteria.length > 0 ? (
              <Box>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1 }}>
                  Grading rubric — {rubricQuery.data.title}
                </Typography>
                <Table size="small">
                  <TableHead>
                    <TableRow>
                      <TableCell>Criterion</TableCell>
                      <TableCell>Description</TableCell>
                      <TableCell align="right">Max pts</TableCell>
                    </TableRow>
                  </TableHead>
                  <TableBody>
                    {rubricQuery.data.criteria.map((c) => (
                      <TableRow key={c.id}>
                        <TableCell>{c.title}</TableCell>
                        <TableCell>{c.description ?? "—"}</TableCell>
                        <TableCell align="right">{c.max_points}</TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </Box>
            ) : null}

            <Divider />

            {blockedByDeadline ? (
              <Alert severity="warning">
                The deadline for this assignment has passed and late submissions are not accepted.
              </Alert>
            ) : (
              <Stack spacing={2}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  {submission ? "Resubmit your work" : "Submit your work"}
                </Typography>
                {submission?.file_name ? (
                  <Typography variant="caption" color="text.secondary">
                    Previously attached file: {submission.file_name}
                  </Typography>
                ) : null}
                <TextField
                  label="Text response"
                  multiline
                  minRows={4}
                  fullWidth
                  placeholder="Write your answer or paste links/notes here…"
                  value={textResponse}
                  onChange={(e) => setTextResponse(e.target.value)}
                />
                <Stack direction="row" spacing={1.5} alignItems="center">
                  <Button
                    component="label"
                    variant="outlined"
                    size="small"
                    startIcon={<UploadFileOutlinedIcon />}
                  >
                    {selectedFile ? "Change file" : "Attach file"}
                    <input
                      type="file"
                      hidden
                      onChange={(e) => setSelectedFile(e.target.files?.[0] ?? null)}
                    />
                  </Button>
                  {selectedFile ? (
                    <Typography variant="caption" color="text.secondary">
                      {selectedFile.name} ({Math.ceil(selectedFile.size / 1024)} KB)
                    </Typography>
                  ) : null}
                </Stack>
              </Stack>
            )}
          </Stack>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
        {!blockedByDeadline ? (
          <Button
            variant="contained"
            disabled={(!textResponse.trim() && !selectedFile) || submitMutation.isPending}
            onClick={() => submitMutation.mutate()}
          >
            {submission ? "Resubmit" : "Submit"}
          </Button>
        ) : null}
      </DialogActions>
    </Dialog>
  );
}
