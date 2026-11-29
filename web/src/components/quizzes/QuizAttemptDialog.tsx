"use client";

import { useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import Checkbox from "@mui/material/Checkbox";
import Radio from "@mui/material/Radio";
import RadioGroup from "@mui/material/RadioGroup";
import FormControlLabel from "@mui/material/FormControlLabel";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { startAttempt, submitAttempt } from "@/lib/api/quizzes";
import { ApiError } from "@/lib/api/http";
import type { AnswerInput, Attempt, AttemptQuestion, MyQuiz } from "@/lib/api/types";

type DraftAnswer = {
  selected: string[];
  text: string;
  number: string;
};

function emptyDraft(): DraftAnswer {
  return { selected: [], text: "", number: "" };
}

function ResultView({ attempt }: { attempt: Attempt }) {
  return (
    <Stack spacing={2}>
      <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
        Score: {attempt.score ?? "—"} / {attempt.max_score ?? "—"}
        {attempt.late ? <Chip size="small" label="Late" color="warning" sx={{ ml: 1 }} /> : null}
      </Typography>
      {attempt.questions.map((q) => (
        <Stack key={q.question_id} spacing={0.5}>
          <Stack direction="row" justifyContent="space-between" alignItems="baseline">
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {q.prompt}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {q.kind === "essay" || q.kind === "file_upload"
                ? q.points_awarded === null
                  ? "Pending review"
                  : `${q.points_awarded} / ${q.points}`
                : q.correct
                  ? `${q.points} / ${q.points}`
                  : `0 / ${q.points}`}
            </Typography>
          </Stack>
          {q.kind === "essay" || q.kind === "short_answer" ? (
            <Typography variant="caption" color="text.secondary">
              Your answer: {q.text_answer || "—"}
            </Typography>
          ) : null}
        </Stack>
      ))}
    </Stack>
  );
}

function QuestionInput({
  question,
  draft,
  onChange,
}: {
  question: AttemptQuestion;
  draft: DraftAnswer;
  onChange: (next: DraftAnswer) => void;
}) {
  if (question.kind === "mcq" || question.kind === "true_false") {
    return (
      <RadioGroup
        value={draft.selected[0] ?? ""}
        onChange={(e) => onChange({ ...draft, selected: [e.target.value] })}
      >
        {(question.options ?? []).map((option) => (
          <FormControlLabel key={option.id} value={option.id} control={<Radio size="small" />} label={option.text} />
        ))}
      </RadioGroup>
    );
  }
  if (question.kind === "multi_select") {
    return (
      <Stack>
        {(question.options ?? []).map((option) => {
          const checked = draft.selected.includes(option.id);
          return (
            <FormControlLabel
              key={option.id}
              control={
                <Checkbox
                  size="small"
                  checked={checked}
                  onChange={() =>
                    onChange({
                      ...draft,
                      selected: checked
                        ? draft.selected.filter((id) => id !== option.id)
                        : [...draft.selected, option.id],
                    })
                  }
                />
              }
              label={option.text}
            />
          );
        })}
      </Stack>
    );
  }
  if (question.kind === "numeric") {
    return (
      <TextField
        label="Answer"
        type="number"
        size="small"
        value={draft.number}
        onChange={(e) => onChange({ ...draft, number: e.target.value })}
      />
    );
  }
  if (question.kind === "essay") {
    return (
      <TextField
        label="Answer"
        multiline
        minRows={3}
        fullWidth
        size="small"
        value={draft.text}
        onChange={(e) => onChange({ ...draft, text: e.target.value })}
      />
    );
  }
  if (question.kind === "file_upload") {
    return (
      <Typography variant="body2" color="text.secondary">
        File upload isn&apos;t supported from this preview yet — this question will be left
        unanswered.
      </Typography>
    );
  }
  return (
    <TextField
      label="Answer"
      size="small"
      fullWidth
      value={draft.text}
      onChange={(e) => onChange({ ...draft, text: e.target.value })}
    />
  );
}

function AttemptForm({ attempt, onSubmitted }: { attempt: Attempt; onSubmitted: (result: Attempt) => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [drafts, setDrafts] = useState<Record<string, DraftAnswer>>(() =>
    Object.fromEntries(attempt.questions.map((q) => [q.question_id, emptyDraft()])),
  );

  const submitMutation = useMutation({
    mutationFn: () => {
      const answers: AnswerInput[] = attempt.questions.map((q) => {
        const draft = drafts[q.question_id] ?? emptyDraft();
        const answer: AnswerInput = { question_id: q.question_id };
        if (q.kind === "mcq" || q.kind === "true_false" || q.kind === "multi_select") {
          answer.selected_options = draft.selected;
        } else if (q.kind === "numeric") {
          answer.number_answer = draft.number === "" ? undefined : Number(draft.number);
        } else if (q.kind === "essay" || q.kind === "short_answer") {
          answer.text_answer = draft.text || undefined;
        }
        return answer;
      });
      return submitAttempt(clientApiOrigin(), accessToken as string, attempt.id, answers);
    },
    onSuccess: (result) => {
      showToast("Quiz submitted.", "success");
      onSubmitted(result);
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not submit this quiz.", "error");
    },
  });

  return (
    <>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          {attempt.questions.map((question, index) => (
            <Stack key={question.question_id} spacing={1}>
              {index > 0 ? <Divider /> : null}
              <Stack direction="row" justifyContent="space-between" alignItems="baseline">
                <Typography variant="body2" sx={{ fontWeight: 600 }}>
                  {question.prompt}
                </Typography>
                <Typography variant="caption" color="text.secondary">
                  {question.points} pt
                </Typography>
              </Stack>
              <QuestionInput
                question={question}
                draft={drafts[question.question_id] ?? emptyDraft()}
                onChange={(next) =>
                  setDrafts((current) => ({ ...current, [question.question_id]: next }))
                }
              />
            </Stack>
          ))}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button variant="contained" disabled={submitMutation.isPending} onClick={() => submitMutation.mutate()}>
          Submit quiz
        </Button>
      </DialogActions>
    </>
  );
}

export default function QuizAttemptDialog({ quiz, onClose }: { quiz: MyQuiz; onClose: () => void }) {
  const { accessToken } = useAuth();
  const [result, setResult] = useState<Attempt | null>(null);

  const attemptQuery = useQuery({
    queryKey: ["start-attempt", quiz.id, accessToken],
    queryFn: () => startAttempt(clientApiOrigin(), accessToken as string, quiz.id),
    enabled: !!accessToken,
    retry: false,
  });

  const attempt = result ?? attemptQuery.data;

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{quiz.title}</DialogTitle>
      {!attempt ? (
        <DialogContent>
          <Typography variant="body2" color={attemptQuery.error ? "error" : "text.secondary"}>
            {attemptQuery.error
              ? attemptQuery.error instanceof ApiError
                ? attemptQuery.error.message
                : "Could not start this quiz."
              : "Loading…"}
          </Typography>
        </DialogContent>
      ) : attempt.submitted_at ? (
        <DialogContent>
          <ResultView attempt={attempt} />
        </DialogContent>
      ) : (
        <AttemptForm attempt={attempt} onSubmitted={setResult} />
      )}
      {!attempt || attempt.submitted_at ? (
        <DialogActions>
          <Button onClick={onClose}>Close</Button>
        </DialogActions>
      ) : null}
    </Dialog>
  );
}
