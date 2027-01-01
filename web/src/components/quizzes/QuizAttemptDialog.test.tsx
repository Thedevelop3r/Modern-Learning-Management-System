import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import ThemeRegistry from "@/theme/ThemeRegistry";
import { ToastProvider } from "@/lib/toast/ToastContext";
import QuizAttemptDialog from "./QuizAttemptDialog";
import * as quizzesApi from "@/lib/api/quizzes";
import { ApiError } from "@/lib/api/http";
import type { Attempt, MyQuiz } from "@/lib/api/types";

vi.mock("@/lib/auth/AuthContext", () => ({
  useAuth: () => ({
    status: "authenticated",
    accessToken: "jwt-token",
    me: {
      id: "student-1",
      display_name: "Zoya Khan",
      email: "zoya@school.edu",
      username: "zoya",
      must_change_password: false,
      two_factor_enabled: false,
      two_factor_required: false,
      roles: ["student"],
      permissions: [],
      organization: { slug: "demo", name: "Demo School" },
    },
    login: vi.fn(),
    logout: vi.fn(),
    restore: vi.fn(),
  }),
}));

const sampleQuiz: MyQuiz = {
  id: "quiz-1",
  section_id: "sec-1",
  title: "Chapter 1 Check",
  instructions: null,
  due_at: null,
  time_limit_minutes: 15,
  max_attempts: 2,
  shuffle_questions: false,
  allow_late: false,
  published: true,
  category_id: null,
  section_code: "A",
  course_code: "CS101",
  course_title: "Intro CS",
  best_score: null,
  attempts_used: 0,
};

const activeAttempt: Attempt = {
  id: "att-1",
  quiz_id: "quiz-1",
  attempt_number: 1,
  started_at: "2026-10-01T09:00:00Z",
  submitted_at: null,
  late: false,
  score: null,
  max_score: 5,
  questions: [
    {
      question_id: "q-1",
      kind: "mcq",
      prompt: "What is 2 + 2?",
      points: 5,
      options: [
        { id: "opt-a", text: "3" },
        { id: "opt-b", text: "4" },
      ],
      selected_options: null,
      text_answer: null,
      number_answer: null,
      correct: null,
      points_awarded: null,
    },
  ],
};

function renderDialog(onClose = vi.fn()) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return {
    onClose,
    ...render(
      <QueryClientProvider client={client}>
        <ThemeRegistry>
          <ToastProvider>
            <QuizAttemptDialog quiz={sampleQuiz} onClose={onClose} />
          </ToastProvider>
        </ThemeRegistry>
      </QueryClientProvider>,
    ),
  };
}

describe("QuizAttemptDialog", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders questions, allows selecting an answer, and submits the attempt", async () => {
    vi.spyOn(quizzesApi, "startAttempt").mockResolvedValue(activeAttempt);
    const submitSpy = vi.spyOn(quizzesApi, "submitAttempt").mockResolvedValue({
      ...activeAttempt,
      submitted_at: "2026-10-01T09:05:00Z",
      score: 5,
      questions: [{ ...activeAttempt.questions[0], correct: true, points_awarded: 5 }],
    });

    renderDialog();

    expect(await screen.findByText("What is 2 + 2?")).toBeTruthy();
    fireEvent.click(screen.getByLabelText("4"));
    fireEvent.click(screen.getByRole("button", { name: "Submit quiz" }));

    await waitFor(() => {
      expect(submitSpy).toHaveBeenCalledWith(expect.any(String), "jwt-token", "att-1", [
        { question_id: "q-1", selected_options: ["opt-b"] },
      ]);
    });
    expect(await screen.findByText(/Score: 5 \/ 5/)).toBeTruthy();
  });

  it("renders an empty attempt with no questions cleanly", async () => {
    vi.spyOn(quizzesApi, "startAttempt").mockResolvedValue({
      ...activeAttempt,
      questions: [],
    });

    renderDialog();

    expect(await screen.findByRole("button", { name: "Submit quiz" })).toBeTruthy();
  });

  it("displays an error message when starting the attempt fails", async () => {
    vi.spyOn(quizzesApi, "startAttempt").mockRejectedValue(
      new ApiError(409, "No attempts remaining", "No attempts remaining"),
    );

    renderDialog();

    expect(await screen.findByText("No attempts remaining")).toBeTruthy();
  });
});
