import { apiRequest } from "./http";
import type { Lesson, LessonBody, Module, ModuleBody, ModuleWithLessons } from "./types";

export function listContent(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<ModuleWithLessons[]> {
  return apiRequest<ModuleWithLessons[]>(origin, `/v1/sections/${sectionId}/content`, {
    accessToken,
  });
}

export function createModule(
  origin: string,
  accessToken: string,
  sectionId: string,
  body: ModuleBody,
): Promise<Module> {
  return apiRequest<Module>(origin, `/v1/sections/${sectionId}/modules`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteModule(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/modules/${id}`, { method: "DELETE", accessToken });
}

export function createLesson(
  origin: string,
  accessToken: string,
  moduleId: string,
  body: LessonBody,
): Promise<Lesson> {
  return apiRequest<Lesson>(origin, `/v1/modules/${moduleId}/lessons`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteLesson(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/lessons/${id}`, { method: "DELETE", accessToken });
}

export function completeLesson(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/lessons/${id}/complete`, {
    method: "POST",
    accessToken,
  });
}
