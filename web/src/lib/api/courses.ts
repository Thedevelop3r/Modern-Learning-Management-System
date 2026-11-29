import { apiRequest } from "./http";
import type { Course, CourseBody } from "./types";

export function listCourses(origin: string, accessToken: string): Promise<Course[]> {
  return apiRequest<Course[]>(origin, "/v1/courses", { accessToken });
}

export function createCourse(
  origin: string,
  accessToken: string,
  body: CourseBody,
): Promise<Course> {
  return apiRequest<Course>(origin, "/v1/courses", { method: "POST", accessToken, body });
}

export function deleteCourse(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/courses/${id}`, { method: "DELETE", accessToken });
}
