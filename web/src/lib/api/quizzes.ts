import { apiRequest } from "./http";
import type {
  AnswerInput,
  Attempt,
  AttemptSummary,
  GradeAnswerBody,
  MyQuiz,
  Question,
  QuestionBody,
  Quiz,
  QuizBody,
  QuizItem,
  QuizItemInput,
} from "./types";

export function listQuestions(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<Question[]> {
  return apiRequest<Question[]>(origin, `/v1/sections/${sectionId}/questions`, { accessToken });
}

export function createQuestion(
  origin: string,
  accessToken: string,
  sectionId: string,
  body: QuestionBody,
): Promise<Question> {
  return apiRequest<Question>(origin, `/v1/sections/${sectionId}/questions`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteQuestion(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/questions/${id}`, { method: "DELETE", accessToken });
}

export function listQuizzes(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<Quiz[]> {
  return apiRequest<Quiz[]>(origin, `/v1/sections/${sectionId}/quizzes`, { accessToken });
}

export function createQuiz(
  origin: string,
  accessToken: string,
  sectionId: string,
  body: QuizBody,
): Promise<Quiz> {
  return apiRequest<Quiz>(origin, `/v1/sections/${sectionId}/quizzes`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteQuiz(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/quizzes/${id}`, { method: "DELETE", accessToken });
}

export function listItems(origin: string, accessToken: string, quizId: string): Promise<QuizItem[]> {
  return apiRequest<QuizItem[]>(origin, `/v1/quizzes/${quizId}/items`, { accessToken });
}

export function setItems(
  origin: string,
  accessToken: string,
  quizId: string,
  items: QuizItemInput[],
): Promise<QuizItem[]> {
  return apiRequest<QuizItem[]>(origin, `/v1/quizzes/${quizId}/items`, {
    method: "PUT",
    accessToken,
    body: items,
  });
}

export function myQuizzes(origin: string, accessToken: string): Promise<MyQuiz[]> {
  return apiRequest<MyQuiz[]>(origin, "/v1/me/quizzes", { accessToken });
}

export function startAttempt(
  origin: string,
  accessToken: string,
  quizId: string,
): Promise<Attempt> {
  return apiRequest<Attempt>(origin, `/v1/quizzes/${quizId}/attempts`, {
    method: "POST",
    accessToken,
  });
}

export function getAttempt(origin: string, accessToken: string, id: string): Promise<Attempt> {
  return apiRequest<Attempt>(origin, `/v1/attempts/${id}`, { accessToken });
}

export function submitAttempt(
  origin: string,
  accessToken: string,
  id: string,
  answers: AnswerInput[],
): Promise<Attempt> {
  return apiRequest<Attempt>(origin, `/v1/attempts/${id}/submit`, {
    method: "PUT",
    accessToken,
    body: answers,
  });
}

export function listAttempts(
  origin: string,
  accessToken: string,
  quizId: string,
): Promise<AttemptSummary[]> {
  return apiRequest<AttemptSummary[]>(origin, `/v1/quizzes/${quizId}/attempts`, { accessToken });
}

export function gradeAnswer(
  origin: string,
  accessToken: string,
  attemptId: string,
  questionId: string,
  body: GradeAnswerBody,
): Promise<Attempt> {
  return apiRequest<Attempt>(origin, `/v1/attempts/${attemptId}/answers/${questionId}/grade`, {
    method: "PATCH",
    accessToken,
    body,
  });
}
