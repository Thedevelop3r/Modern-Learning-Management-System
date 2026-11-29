import { afterEach, describe, expect, it, vi } from "vitest";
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
  myQuizzes,
  setItems,
  startAttempt,
  submitAttempt,
} from "./quizzes";

describe("quizzes api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists a section's question bank", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listQuestions("http://api.test", "token-123", "section-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/questions");
    expect(init.method).toBe("GET");
  });

  it("creates a question with a POST to /v1/sections/{id}/questions", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createQuestion("http://api.test", "token-123", "section-1", {
      kind: "mcq",
      prompt: "2 + 2?",
      options: [{ id: "a", text: "4" }],
      correct_options: ["a"],
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/questions");
    expect(init.method).toBe("POST");
  });

  it("deletes a question with a DELETE to /v1/questions/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteQuestion("http://api.test", "token-123", "question-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/questions/question-1");
    expect(init.method).toBe("DELETE");
  });

  it("lists a section's quizzes", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listQuizzes("http://api.test", "token-123", "section-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/quizzes");
  });

  it("creates a quiz with a POST to /v1/sections/{id}/quizzes", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createQuiz("http://api.test", "token-123", "section-1", { title: "Midterm" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/sections/section-1/quizzes");
    expect(init.method).toBe("POST");
  });

  it("deletes a quiz with a DELETE to /v1/quizzes/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteQuiz("http://api.test", "token-123", "quiz-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/quizzes/quiz-1");
    expect(init.method).toBe("DELETE");
  });

  it("lists a quiz's items", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listItems("http://api.test", "token-123", "quiz-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/quizzes/quiz-1/items");
  });

  it("replaces a quiz's items with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await setItems("http://api.test", "token-123", "quiz-1", [
      { question_id: "question-1", points: 2 },
    ]);

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/quizzes/quiz-1/items");
    expect(init.method).toBe("PUT");
  });

  it("reads the caller's own quizzes", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myQuizzes("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/quizzes");
  });

  it("starts an attempt with a POST to /v1/quizzes/{id}/attempts", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);

    await startAttempt("http://api.test", "token-123", "quiz-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/quizzes/quiz-1/attempts");
    expect(init.method).toBe("POST");
  });

  it("reads an attempt with a GET to /v1/attempts/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await getAttempt("http://api.test", "token-123", "attempt-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/attempts/attempt-1");
    expect(init.method).toBe("GET");
  });

  it("submits an attempt with a PUT to /v1/attempts/{id}/submit", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await submitAttempt("http://api.test", "token-123", "attempt-1", [
      { question_id: "question-1", selected_options: ["0"] },
    ]);

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/attempts/attempt-1/submit");
    expect(init.method).toBe("PUT");
  });

  it("lists a quiz's attempts", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listAttempts("http://api.test", "token-123", "quiz-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/quizzes/quiz-1/attempts");
  });

  it("grades an answer with a PATCH", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await gradeAnswer("http://api.test", "token-123", "attempt-1", "question-1", {
      points_awarded: 4,
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/attempts/attempt-1/answers/question-1/grade");
    expect(init.method).toBe("PATCH");
  });
});
