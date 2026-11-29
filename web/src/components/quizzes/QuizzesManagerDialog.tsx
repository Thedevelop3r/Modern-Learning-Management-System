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
import MenuItem from "@mui/material/MenuItem";
import IconButton from "@mui/material/IconButton";
import Checkbox from "@mui/material/Checkbox";
import FormControlLabel from "@mui/material/FormControlLabel";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import AddOutlinedIcon from "@mui/icons-material/AddOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import ListAltOutlinedIcon from "@mui/icons-material/ListAltOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import RateReviewOutlinedIcon from "@mui/icons-material/RateReviewOutlined";
import {
  createQuestion,
  createQuiz,
  deleteQuestion,
  deleteQuiz,
  getAttempt,
  gradeAnswer,
  listAttempts,
  listItems,
  listQuestions,
  listQuizzes,
  setItems,
} from "@/lib/api/quizzes";
import { ApiError } from "@/lib/api/http";
import type {
  Attempt,
  AttemptSummary,
  Question,
  QuestionKind,
  Quiz,
  QuizItem,
  QuizItemInput,
} from "@/lib/api/types";

const QUESTION_KINDS: { value: QuestionKind; label: string }[] = [
  { value: "mcq", label: "Multiple choice (one answer)" },
  { value: "multi_select", label: "Multiple choice (several answers)" },
  { value: "true_false", label: "True / false" },
  { value: "short_answer", label: "Short answer" },
  { value: "numeric", label: "Numeric" },
  { value: "essay", label: "Essay (manually graded)" },
  { value: "file_upload", label: "File upload (manually graded)" },
];

function AddQuestionDialog({ sectionId, onClose }: { sectionId: string; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [kind, setKind] = useState<QuestionKind>("mcq");
  const [prompt, setPrompt] = useState("");
  const [optionsText, setOptionsText] = useState("");
  const [correctOptionIndexes, setCorrectOptionIndexes] = useState("");
  const [trueFalseCorrect, setTrueFalseCorrect] = useState<"true" | "false">("true");
  const [answersText, setAnswersText] = useState("");
  const [correctNumber, setCorrectNumber] = useState("");
  const [numericTolerance, setNumericTolerance] = useState("0");
  const [defaultPoints, setDefaultPoints] = useState("1");

  const optionLines = optionsText
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

  const createMutation = useMutation({
    mutationFn: () => {
      if (kind === "mcq" || kind === "multi_select") {
        const options = optionLines.map((text, index) => ({ id: String(index), text }));
        const correctIds = correctOptionIndexes
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean);
        return createQuestion(clientApiOrigin(), accessToken as string, sectionId, {
          kind,
          prompt,
          options,
          correct_options: correctIds,
          default_points: Number(defaultPoints),
        });
      }
      if (kind === "true_false") {
        return createQuestion(clientApiOrigin(), accessToken as string, sectionId, {
          kind,
          prompt,
          correct_options: [trueFalseCorrect],
          default_points: Number(defaultPoints),
        });
      }
      if (kind === "short_answer") {
        const answers = answersText
          .split("\n")
          .map((line) => line.trim())
          .filter(Boolean);
        return createQuestion(clientApiOrigin(), accessToken as string, sectionId, {
          kind,
          prompt,
          correct_answers: answers,
          default_points: Number(defaultPoints),
        });
      }
      if (kind === "numeric") {
        return createQuestion(clientApiOrigin(), accessToken as string, sectionId, {
          kind,
          prompt,
          correct_number: Number(correctNumber),
          numeric_tolerance: Number(numericTolerance),
          default_points: Number(defaultPoints),
        });
      }
      return createQuestion(clientApiOrigin(), accessToken as string, sectionId, {
        kind,
        prompt,
        default_points: Number(defaultPoints),
      });
    },
    onSuccess: () => {
      showToast("Question added.", "success");
      queryClient.invalidateQueries({ queryKey: ["questions", sectionId] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this question.", "error");
    },
  });

  const canSubmit =
    !!prompt &&
    ((kind !== "mcq" && kind !== "multi_select") || (optionLines.length >= 2 && !!correctOptionIndexes)) &&
    (kind !== "short_answer" || !!answersText.trim()) &&
    (kind !== "numeric" || correctNumber !== "");

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>Add question</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField
            select
            label="Kind"
            size="small"
            value={kind}
            onChange={(e) => setKind(e.target.value as QuestionKind)}
          >
            {QUESTION_KINDS.map((k) => (
              <MenuItem key={k.value} value={k.value}>
                {k.label}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            label="Prompt"
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            multiline
            minRows={2}
            fullWidth
            size="small"
          />
          {kind === "mcq" || kind === "multi_select" ? (
            <>
              <TextField
                label="Options (one per line)"
                value={optionsText}
                onChange={(e) => setOptionsText(e.target.value)}
                multiline
                minRows={3}
                fullWidth
                size="small"
                helperText="Each line becomes an option, numbered from 0."
              />
              <TextField
                label="Correct option numbers"
                value={correctOptionIndexes}
                onChange={(e) => setCorrectOptionIndexes(e.target.value)}
                fullWidth
                size="small"
                helperText="Comma-separated line numbers (starting at 0) that are correct."
              />
            </>
          ) : null}
          {kind === "true_false" ? (
            <TextField
              select
              label="Correct answer"
              size="small"
              value={trueFalseCorrect}
              onChange={(e) => setTrueFalseCorrect(e.target.value as "true" | "false")}
            >
              <MenuItem value="true">True</MenuItem>
              <MenuItem value="false">False</MenuItem>
            </TextField>
          ) : null}
          {kind === "short_answer" ? (
            <TextField
              label="Acceptable answers (one per line)"
              value={answersText}
              onChange={(e) => setAnswersText(e.target.value)}
              multiline
              minRows={2}
              fullWidth
              size="small"
              helperText="Matched trimmed, case-insensitively."
            />
          ) : null}
          {kind === "numeric" ? (
            <Stack direction="row" spacing={2}>
              <TextField
                label="Correct number"
                type="number"
                value={correctNumber}
                onChange={(e) => setCorrectNumber(e.target.value)}
                size="small"
                fullWidth
              />
              <TextField
                label="Tolerance"
                type="number"
                value={numericTolerance}
                onChange={(e) => setNumericTolerance(e.target.value)}
                size="small"
                fullWidth
              />
            </Stack>
          ) : null}
          <TextField
            label="Default points"
            type="number"
            value={defaultPoints}
            onChange={(e) => setDefaultPoints(e.target.value)}
            size="small"
          />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={!canSubmit || createMutation.isPending} onClick={() => createMutation.mutate()}>
          Add
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function QuestionBankSection({ sectionId }: { sectionId: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);

  const questionsQuery = useQuery({
    queryKey: ["questions", sectionId, accessToken],
    queryFn: () => listQuestions(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken,
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteQuestion(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Question deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["questions", sectionId] });
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError
          ? error.message
          : "Could not delete this question — remove it from its quizzes first.",
        "error",
      );
    },
  });

  return (
    <Stack spacing={1}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
          Question bank
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>
      {questionsQuery.isPending ? (
        <Typography variant="body2" color="text.secondary">
          Loading…
        </Typography>
      ) : null}
      {(questionsQuery.data ?? []).length === 0 && !questionsQuery.isPending ? (
        <Typography variant="body2" color="text.secondary">
          No questions yet.
        </Typography>
      ) : null}
      {(questionsQuery.data ?? []).map((q: Question) => (
        <Stack key={q.id} direction="row" alignItems="center" justifyContent="space-between">
          <Stack direction="row" spacing={1} alignItems="center">
            <Typography variant="body2">{q.prompt}</Typography>
            <Chip size="small" label={q.kind} variant="outlined" />
            <Chip size="small" label={`${q.default_points} pt`} />
          </Stack>
          <IconButton
            size="small"
            aria-label="Delete question"
            disabled={deleteMutation.isPending}
            onClick={() => deleteMutation.mutate(q.id)}
          >
            <DeleteOutlineIcon fontSize="small" />
          </IconButton>
        </Stack>
      ))}
      {dialogOpen ? <AddQuestionDialog sectionId={sectionId} onClose={() => setDialogOpen(false)} /> : null}
    </Stack>
  );
}

function ItemsForm({
  quiz,
  questions,
  initialItems,
  onClose,
}: {
  quiz: Quiz;
  questions: Question[];
  initialItems: QuizItem[];
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [selections, setSelections] = useState<Record<string, string>>(() =>
    Object.fromEntries(initialItems.map((item) => [item.question_id, String(item.points)])),
  );

  const saveMutation = useMutation({
    mutationFn: () => {
      const items: QuizItemInput[] = Object.entries(selections)
        .filter(([, points]) => points !== "")
        .map(([question_id, points]) => ({ question_id, points: Number(points) }));
      return setItems(clientApiOrigin(), accessToken as string, quiz.id, items);
    },
    onSuccess: () => {
      showToast("Quiz questions saved.", "success");
      queryClient.invalidateQueries({ queryKey: ["quiz-items", quiz.id] });
      onClose();
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not save this quiz's questions.",
        "error",
      );
    },
  });

  function toggle(questionId: string, defaultPoints: number) {
    setSelections((current) => {
      const next = { ...current };
      if (questionId in next) {
        delete next[questionId];
      } else {
        next[questionId] = String(defaultPoints);
      }
      return next;
    });
  }

  return (
    <>
      <DialogContent>
        <Stack spacing={1} sx={{ mt: 1 }}>
          {questions.length === 0 ? (
            <Typography variant="body2" color="text.secondary">
              This section has no questions yet — add some to the question bank first.
            </Typography>
          ) : null}
          {questions.map((q) => {
            const checked = q.id in selections;
            return (
              <Stack key={q.id} direction="row" alignItems="center" spacing={1}>
                <Checkbox checked={checked} onChange={() => toggle(q.id, q.default_points)} />
                <Typography variant="body2" sx={{ flex: 1 }}>
                  {q.prompt}
                </Typography>
                <TextField
                  label="Points"
                  type="number"
                  size="small"
                  disabled={!checked}
                  value={selections[q.id] ?? ""}
                  onChange={(e) => setSelections((current) => ({ ...current, [q.id]: e.target.value }))}
                  sx={{ width: 90 }}
                />
              </Stack>
            );
          })}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          disabled={Object.keys(selections).length === 0 || saveMutation.isPending}
          onClick={() => saveMutation.mutate()}
        >
          Save
        </Button>
      </DialogActions>
    </>
  );
}

function ItemsDialog({ quiz, onClose }: { quiz: Quiz; onClose: () => void }) {
  const { accessToken } = useAuth();

  const questionsQuery = useQuery({
    queryKey: ["questions", quiz.section_id, accessToken],
    queryFn: () => listQuestions(clientApiOrigin(), accessToken as string, quiz.section_id),
    enabled: !!accessToken,
  });

  const itemsQuery = useQuery({
    queryKey: ["quiz-items", quiz.id, accessToken],
    queryFn: () => listItems(clientApiOrigin(), accessToken as string, quiz.id),
    enabled: !!accessToken,
  });

  const isLoading = questionsQuery.isPending || itemsQuery.isPending;

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>&quot;{quiz.title}&quot; — questions</DialogTitle>
      {isLoading || !questionsQuery.data || !itemsQuery.data ? (
        <DialogContent>
          <Typography variant="body2" color="text.secondary">
            Loading…
          </Typography>
        </DialogContent>
      ) : (
        <ItemsForm
          quiz={quiz}
          questions={questionsQuery.data}
          initialItems={itemsQuery.data}
          onClose={onClose}
        />
      )}
    </Dialog>
  );
}

function AddQuizDialog({ sectionId, onClose }: { sectionId: string; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [title, setTitle] = useState("");
  const [instructions, setInstructions] = useState("");
  const [dueAt, setDueAt] = useState("");
  const [timeLimit, setTimeLimit] = useState("");
  const [maxAttempts, setMaxAttempts] = useState("");
  const [shuffleQuestions, setShuffleQuestions] = useState(false);
  const [allowLate, setAllowLate] = useState(true);
  const [published, setPublished] = useState(true);

  const createMutation = useMutation({
    mutationFn: () =>
      createQuiz(clientApiOrigin(), accessToken as string, sectionId, {
        title,
        instructions: instructions || undefined,
        due_at: dueAt ? new Date(dueAt).toISOString() : undefined,
        time_limit_minutes: timeLimit ? Number(timeLimit) : undefined,
        max_attempts: maxAttempts ? Number(maxAttempts) : undefined,
        shuffle_questions: shuffleQuestions,
        allow_late: allowLate,
        published,
      }),
    onSuccess: () => {
      showToast("Quiz added.", "success");
      queryClient.invalidateQueries({ queryKey: ["quizzes", sectionId] });
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this quiz.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Add quiz</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <TextField label="Title" value={title} onChange={(e) => setTitle(e.target.value)} fullWidth size="small" />
          <TextField
            label="Instructions"
            value={instructions}
            onChange={(e) => setInstructions(e.target.value)}
            multiline
            minRows={2}
            fullWidth
            size="small"
          />
          <TextField
            label="Due"
            type="datetime-local"
            value={dueAt}
            onChange={(e) => setDueAt(e.target.value)}
            InputLabelProps={{ shrink: true }}
            fullWidth
            size="small"
          />
          <Stack direction="row" spacing={2}>
            <TextField
              label="Time limit (min)"
              type="number"
              value={timeLimit}
              onChange={(e) => setTimeLimit(e.target.value)}
              size="small"
              fullWidth
            />
            <TextField
              label="Max attempts"
              type="number"
              value={maxAttempts}
              onChange={(e) => setMaxAttempts(e.target.value)}
              size="small"
              fullWidth
            />
          </Stack>
          <FormControlLabel
            control={<Checkbox checked={shuffleQuestions} onChange={(e) => setShuffleQuestions(e.target.checked)} />}
            label="Shuffle question order"
          />
          <FormControlLabel
            control={<Checkbox checked={allowLate} onChange={(e) => setAllowLate(e.target.checked)} />}
            label="Allow late submission"
          />
          <FormControlLabel
            control={<Checkbox checked={published} onChange={(e) => setPublished(e.target.checked)} />}
            label="Published"
          />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={!title || createMutation.isPending} onClick={() => createMutation.mutate()}>
          Add
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function GradeAttemptForm({ attempt: initialAttempt, onClose }: { attempt: Attempt; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [attempt, setAttempt] = useState(initialAttempt);
  const [drafts, setDrafts] = useState<Record<string, string>>({});

  const gradeMutation = useMutation({
    mutationFn: ({ questionId, points }: { questionId: string; points: number }) =>
      gradeAnswer(clientApiOrigin(), accessToken as string, attempt.id, questionId, {
        points_awarded: points,
      }),
    onSuccess: (updated) => {
      showToast("Answer graded.", "success");
      setAttempt(updated);
      queryClient.invalidateQueries({ queryKey: ["attempts"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save this grade.", "error");
    },
  });

  const gradable = attempt.questions.filter((q) => q.kind === "essay" || q.kind === "file_upload");

  return (
    <>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          {gradable.length === 0 ? (
            <Typography variant="body2" color="text.secondary">
              This attempt has no manually graded questions.
            </Typography>
          ) : null}
          {gradable.map((q) => {
            const draft = drafts[q.question_id] ?? q.points_awarded?.toString() ?? "";
            return (
              <Stack key={q.question_id} spacing={1}>
                <Stack direction="row" justifyContent="space-between" alignItems="baseline">
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {q.prompt}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    / {q.points}
                  </Typography>
                </Stack>
                {q.kind === "essay" ? (
                  <Typography variant="body2" sx={{ whiteSpace: "pre-wrap" }}>
                    {q.text_answer || "(no answer given)"}
                  </Typography>
                ) : (
                  <Typography variant="body2" color="text.secondary">
                    {q.has_file ? "A file was uploaded for this answer." : "No file was uploaded."}
                  </Typography>
                )}
                <Stack direction="row" spacing={1} alignItems="center">
                  <TextField
                    label="Points awarded"
                    type="number"
                    size="small"
                    value={draft}
                    onChange={(e) => setDrafts((d) => ({ ...d, [q.question_id]: e.target.value }))}
                    sx={{ width: 140 }}
                  />
                  <Button
                    size="small"
                    disabled={draft === "" || gradeMutation.isPending}
                    onClick={() => gradeMutation.mutate({ questionId: q.question_id, points: Number(draft) })}
                  >
                    Save
                  </Button>
                  {q.points_awarded !== null ? (
                    <Chip size="small" color="success" label={`Graded: ${q.points_awarded}`} />
                  ) : (
                    <Chip size="small" color="warning" label="Pending" />
                  )}
                </Stack>
              </Stack>
            );
          })}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </>
  );
}

function GradeAttemptDialog({ attemptId, onClose }: { attemptId: string; onClose: () => void }) {
  const { accessToken } = useAuth();

  const attemptQuery = useQuery({
    queryKey: ["attempt", attemptId, accessToken],
    queryFn: () => getAttempt(clientApiOrigin(), accessToken as string, attemptId),
    enabled: !!accessToken,
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>Grade attempt</DialogTitle>
      {attemptQuery.data ? (
        <GradeAttemptForm attempt={attemptQuery.data} onClose={onClose} />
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

function AttemptsReviewDialog({ quiz, onClose }: { quiz: Quiz; onClose: () => void }) {
  const { accessToken } = useAuth();
  const [gradingAttemptId, setGradingAttemptId] = useState<string | null>(null);

  const attemptsQuery = useQuery({
    queryKey: ["attempts", quiz.id, accessToken],
    queryFn: () => listAttempts(clientApiOrigin(), accessToken as string, quiz.id),
    enabled: !!accessToken,
  });

  const attempts: AttemptSummary[] = attemptsQuery.data ?? [];

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>&quot;{quiz.title}&quot; — attempts</DialogTitle>
      <DialogContent>
        <Stack spacing={1} sx={{ mt: 1 }}>
          {attemptsQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              Loading…
            </Typography>
          ) : null}
          {attempts.length === 0 && !attemptsQuery.isPending ? (
            <Typography variant="body2" color="text.secondary">
              No one has attempted this quiz yet.
            </Typography>
          ) : null}
          {attempts.map((a) => (
            <Stack key={a.id} direction="row" alignItems="center" justifyContent="space-between">
              <Stack direction="row" spacing={1} alignItems="center">
                <Typography variant="body2">
                  {a.display_name} (#{a.attempt_number})
                </Typography>
                {a.submitted_at ? (
                  <Chip size="small" label={`${a.score ?? "—"} / ${a.max_score ?? "—"}`} variant="outlined" />
                ) : (
                  <Chip size="small" label="In progress" variant="outlined" />
                )}
                {a.late ? <Chip size="small" color="warning" label="Late" /> : null}
                {a.needs_grading ? <Chip size="small" color="warning" label="Needs grading" /> : null}
              </Stack>
              {a.submitted_at ? (
                <Button size="small" onClick={() => setGradingAttemptId(a.id)}>
                  Review
                </Button>
              ) : null}
            </Stack>
          ))}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
      {gradingAttemptId ? (
        <GradeAttemptDialog attemptId={gradingAttemptId} onClose={() => setGradingAttemptId(null)} />
      ) : null}
    </Dialog>
  );
}

function QuizzesSection({ sectionId }: { sectionId: string }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [itemsFor, setItemsFor] = useState<Quiz | null>(null);
  const [attemptsFor, setAttemptsFor] = useState<Quiz | null>(null);

  const quizzesQuery = useQuery({
    queryKey: ["quizzes", sectionId, accessToken],
    queryFn: () => listQuizzes(clientApiOrigin(), accessToken as string, sectionId),
    enabled: !!accessToken,
  });

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteQuiz(clientApiOrigin(), accessToken as string, id),
    onSuccess: () => {
      showToast("Quiz deleted.", "success");
      queryClient.invalidateQueries({ queryKey: ["quizzes", sectionId] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not delete this quiz.", "error");
    },
  });

  return (
    <Stack spacing={1}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
          Quizzes
        </Typography>
        <Button size="small" startIcon={<AddOutlinedIcon />} onClick={() => setDialogOpen(true)}>
          Add
        </Button>
      </Stack>
      {quizzesQuery.isPending ? (
        <Typography variant="body2" color="text.secondary">
          Loading…
        </Typography>
      ) : null}
      {(quizzesQuery.data ?? []).length === 0 && !quizzesQuery.isPending ? (
        <Typography variant="body2" color="text.secondary">
          No quizzes yet.
        </Typography>
      ) : null}
      {(quizzesQuery.data ?? []).map((quiz) => (
        <Stack key={quiz.id} direction="row" alignItems="center" justifyContent="space-between">
          <Stack direction="row" spacing={1} alignItems="center">
            <Typography variant="body2">{quiz.title}</Typography>
            {!quiz.published ? <Chip size="small" label="Unpublished" color="warning" /> : null}
            {quiz.due_at ? <Chip size="small" label={`Due ${quiz.due_at.slice(0, 10)}`} variant="outlined" /> : null}
          </Stack>
          <Stack direction="row" spacing={0.5}>
            <Button size="small" startIcon={<ListAltOutlinedIcon />} onClick={() => setItemsFor(quiz)}>
              Questions
            </Button>
            <Button size="small" startIcon={<RateReviewOutlinedIcon />} onClick={() => setAttemptsFor(quiz)}>
              Attempts
            </Button>
            <IconButton
              size="small"
              aria-label="Delete quiz"
              disabled={deleteMutation.isPending}
              onClick={() => deleteMutation.mutate(quiz.id)}
            >
              <DeleteOutlineIcon fontSize="small" />
            </IconButton>
          </Stack>
        </Stack>
      ))}
      {dialogOpen ? <AddQuizDialog sectionId={sectionId} onClose={() => setDialogOpen(false)} /> : null}
      {itemsFor ? <ItemsDialog quiz={itemsFor} onClose={() => setItemsFor(null)} /> : null}
      {attemptsFor ? (
        <AttemptsReviewDialog quiz={attemptsFor} onClose={() => setAttemptsFor(null)} />
      ) : null}
    </Stack>
  );
}

export default function QuizzesManagerDialog({
  sectionId,
  sectionLabel,
  onClose,
}: {
  sectionId: string;
  sectionLabel: string;
  onClose: () => void;
}) {
  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{sectionLabel} — quizzes</DialogTitle>
      <DialogContent>
        <Stack spacing={3}>
          <QuestionBankSection sectionId={sectionId} />
          <Divider />
          <QuizzesSection sectionId={sectionId} />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}
