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
import IconButton from "@mui/material/IconButton";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { getRubricScores, putRubric, putRubricScores } from "@/lib/api/rubrics";
import { ApiError } from "@/lib/api/http";
import type { CriterionScore, Rubric, RubricCriterionInput, Submission } from "@/lib/api/types";

const EMPTY_CRITERION: RubricCriterionInput = { title: "", description: "", max_points: 10 };

export function RubricFormDialog({
  assignmentId,
  existingRubric,
  onClose,
}: {
  assignmentId: string;
  existingRubric: Rubric | null;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [title, setTitle] = useState(existingRubric?.title ?? "");
  const [criteria, setCriteria] = useState<RubricCriterionInput[]>(
    existingRubric
      ? existingRubric.criteria.map((c) => ({
          title: c.title,
          description: c.description ?? "",
          max_points: c.max_points,
        }))
      : [{ ...EMPTY_CRITERION }],
  );

  function updateCriterion(index: number, patch: Partial<RubricCriterionInput>) {
    setCriteria((current) => current.map((c, i) => (i === index ? { ...c, ...patch } : c)));
  }

  const saveMutation = useMutation({
    mutationFn: () =>
      putRubric(clientApiOrigin(), accessToken as string, assignmentId, { title, criteria }),
    onSuccess: () => {
      showToast("Rubric saved.", "success");
      queryClient.invalidateQueries({ queryKey: ["rubric", assignmentId] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save this rubric.", "error");
    },
  });

  const canSubmit = !!title && criteria.every((c) => !!c.title && c.max_points > 0);

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{existingRubric ? "Edit rubric" : "Add rubric"}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField label="Rubric title" value={title} onChange={(e) => setTitle(e.target.value)} fullWidth size="small" />
          <Typography variant="body2" color="text.secondary">
            The assignment&apos;s max points becomes the sum of these criteria.
          </Typography>
          {criteria.map((criterion, index) => (
            <Stack key={index} direction="row" spacing={1} alignItems="center">
              <TextField
                label="Criterion"
                size="small"
                value={criterion.title}
                onChange={(e) => updateCriterion(index, { title: e.target.value })}
                sx={{ flex: 1 }}
              />
              <TextField
                label="Description"
                size="small"
                value={criterion.description}
                onChange={(e) => updateCriterion(index, { description: e.target.value })}
                sx={{ flex: 1 }}
              />
              <TextField
                label="Max points"
                type="number"
                size="small"
                value={criterion.max_points}
                onChange={(e) => updateCriterion(index, { max_points: Number(e.target.value) })}
                sx={{ width: 110 }}
              />
              <IconButton
                size="small"
                aria-label="Remove criterion"
                disabled={criteria.length === 1}
                onClick={() => setCriteria((current) => current.filter((_, i) => i !== index))}
              >
                <DeleteOutlineIcon fontSize="small" />
              </IconButton>
            </Stack>
          ))}
          <Button
            size="small"
            startIcon={<AddOutlinedIcon />}
            onClick={() => setCriteria((current) => [...current, { ...EMPTY_CRITERION }])}
            sx={{ alignSelf: "flex-start" }}
          >
            Add criterion
          </Button>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={!canSubmit || saveMutation.isPending} onClick={() => saveMutation.mutate()}>
          Save
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function RubricScoreForm({
  rubric,
  submission,
  existingScores,
  onClose,
}: {
  rubric: Rubric;
  submission: Submission;
  existingScores: CriterionScore[];
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const byCriterion = new Map(existingScores.map((s) => [s.criterion_id, s]));
  const [points, setPoints] = useState<Record<string, string>>(() =>
    Object.fromEntries(
      rubric.criteria.map((c) => [c.id, byCriterion.get(c.id)?.points.toString() ?? ""]),
    ),
  );
  const [comments, setComments] = useState<Record<string, string>>(() =>
    Object.fromEntries(rubric.criteria.map((c) => [c.id, byCriterion.get(c.id)?.comment ?? ""])),
  );
  const [feedback, setFeedback] = useState(submission.feedback ?? "");

  const saveMutation = useMutation({
    mutationFn: () =>
      putRubricScores(clientApiOrigin(), accessToken as string, submission.id, {
        scores: rubric.criteria.map((c) => ({
          criterion_id: c.id,
          points: Number(points[c.id] || 0),
          comment: comments[c.id] || undefined,
        })),
        feedback: feedback || undefined,
      }),
    onSuccess: () => {
      showToast("Rubric scores saved.", "success");
      queryClient.invalidateQueries({ queryKey: ["submissions", submission.assignment_id] });
      onClose();
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not save these rubric scores.",
        "error",
      );
    },
  });

  const canSubmit = rubric.criteria.every((c) => points[c.id] !== "");

  return (
    <>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          {rubric.criteria.map((criterion) => (
            <Stack key={criterion.id} spacing={1}>
              <Stack direction="row" justifyContent="space-between" alignItems="baseline">
                <Typography variant="body2" sx={{ fontWeight: 600 }}>
                  {criterion.title}
                </Typography>
                <Typography variant="caption" color="text.secondary">
                  / {criterion.max_points}
                </Typography>
              </Stack>
              {criterion.description ? (
                <Typography variant="caption" color="text.secondary">
                  {criterion.description}
                </Typography>
              ) : null}
              <Stack direction="row" spacing={1}>
                <TextField
                  label="Points"
                  type="number"
                  size="small"
                  value={points[criterion.id] ?? ""}
                  onChange={(e) => setPoints((p) => ({ ...p, [criterion.id]: e.target.value }))}
                  sx={{ width: 110 }}
                />
                <TextField
                  label="Comment"
                  size="small"
                  value={comments[criterion.id] ?? ""}
                  onChange={(e) => setComments((c) => ({ ...c, [criterion.id]: e.target.value }))}
                  fullWidth
                />
              </Stack>
            </Stack>
          ))}
          <TextField
            label="Overall feedback"
            multiline
            minRows={2}
            value={feedback}
            onChange={(e) => setFeedback(e.target.value)}
            fullWidth
            size="small"
          />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={!canSubmit || saveMutation.isPending} onClick={() => saveMutation.mutate()}>
          Save
        </Button>
      </DialogActions>
    </>
  );
}

export function RubricScoreDialog({
  rubric,
  submission,
  onClose,
}: {
  rubric: Rubric;
  submission: Submission;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();

  const scoresQuery = useQuery({
    queryKey: ["rubric-scores", submission.id, accessToken],
    queryFn: () => getRubricScores(clientApiOrigin(), accessToken as string, submission.id),
    enabled: !!accessToken,
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>
        Grade {submission.display_name}
        <Typography variant="body2" color="text.secondary">
          {rubric.title}
        </Typography>
      </DialogTitle>
      {scoresQuery.data ? (
        <RubricScoreForm
          rubric={rubric}
          submission={submission}
          existingScores={scoresQuery.data}
          onClose={onClose}
        />
      ) : (
        <DialogContent>
          <Typography variant="body2" color="text.secondary">
            Loading…
          </Typography>
        </DialogContent>
      )}
    </Dialog>
  );
}
