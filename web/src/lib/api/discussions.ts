import { apiRequest } from "./http";

export interface DiscussionThread {
  id: string;
  section_id: string;
  author_user_id: string;
  author_name: string;
  title: string;
  body: string;
  resolved: boolean;
  reply_count: number;
  created_at: string;
}

export interface DiscussionReply {
  id: string;
  discussion_id: string;
  author_user_id: string;
  author_name: string;
  body: string;
  endorsed: boolean;
  created_at: string;
}

export interface LessonNote {
  lesson_id: string;
  note: string;
  bookmarked: boolean;
  updated_at: string;
}

export function listDiscussions(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<DiscussionThread[]> {
  return apiRequest<DiscussionThread[]>(origin, `/v1/sections/${sectionId}/discussions`, {
    accessToken,
  });
}

export function createDiscussion(
  origin: string,
  accessToken: string,
  sectionId: string,
  body: { title: string; body: string },
): Promise<DiscussionThread> {
  return apiRequest<DiscussionThread>(origin, `/v1/sections/${sectionId}/discussions`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function listDiscussionReplies(
  origin: string,
  accessToken: string,
  discussionId: string,
): Promise<DiscussionReply[]> {
  return apiRequest<DiscussionReply[]>(origin, `/v1/discussions/${discussionId}/replies`, {
    accessToken,
  });
}

export function createDiscussionReply(
  origin: string,
  accessToken: string,
  discussionId: string,
  body: { body: string },
): Promise<DiscussionReply> {
  return apiRequest<DiscussionReply>(origin, `/v1/discussions/${discussionId}/replies`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function listMySectionNotes(
  origin: string,
  accessToken: string,
  sectionId: string,
): Promise<LessonNote[]> {
  return apiRequest<LessonNote[]>(origin, `/v1/sections/${sectionId}/my-notes`, { accessToken });
}

export function upsertMyLessonNote(
  origin: string,
  accessToken: string,
  lessonId: string,
  body: { note: string; bookmarked: boolean },
): Promise<LessonNote> {
  return apiRequest<LessonNote>(origin, `/v1/lessons/${lessonId}/my-note`, {
    method: "PUT",
    accessToken,
    body,
  });
}
