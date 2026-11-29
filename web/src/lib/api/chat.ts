import { apiRequest } from "./http";
import type {
  AddChatParticipantBody,
  ChatMessage,
  ChatParticipant,
  Conversation,
  MessageReport,
  ReportMessageBody,
  ResolveReportBody,
  SendMessageBody,
  StartConversationBody,
} from "./types";

export function listConversations(origin: string, accessToken: string): Promise<Conversation[]> {
  return apiRequest<Conversation[]>(origin, "/v1/me/conversations", { accessToken });
}

export function startConversation(
  origin: string,
  accessToken: string,
  body: StartConversationBody,
): Promise<Conversation> {
  return apiRequest<Conversation>(origin, "/v1/me/conversations", {
    method: "POST",
    accessToken,
    body,
  });
}

export function listMessages(
  origin: string,
  accessToken: string,
  conversationId: string,
): Promise<ChatMessage[]> {
  return apiRequest<ChatMessage[]>(origin, `/v1/conversations/${conversationId}/messages`, {
    accessToken,
  });
}

export function sendMessage(
  origin: string,
  accessToken: string,
  conversationId: string,
  body: SendMessageBody,
): Promise<ChatMessage> {
  return apiRequest<ChatMessage>(origin, `/v1/conversations/${conversationId}/messages`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function markConversationRead(
  origin: string,
  accessToken: string,
  conversationId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/conversations/${conversationId}/read`, {
    method: "PUT",
    accessToken,
  });
}

export function listChatParticipants(
  origin: string,
  accessToken: string,
  conversationId: string,
): Promise<ChatParticipant[]> {
  return apiRequest<ChatParticipant[]>(origin, `/v1/conversations/${conversationId}/participants`, {
    accessToken,
  });
}

export function addChatParticipant(
  origin: string,
  accessToken: string,
  conversationId: string,
  body: AddChatParticipantBody,
): Promise<ChatParticipant> {
  return apiRequest<ChatParticipant>(
    origin,
    `/v1/conversations/${conversationId}/participants`,
    { method: "POST", accessToken, body },
  );
}

export function removeChatParticipant(
  origin: string,
  accessToken: string,
  conversationId: string,
  userId: string,
): Promise<void> {
  return apiRequest<void>(
    origin,
    `/v1/conversations/${conversationId}/participants/${userId}`,
    { method: "DELETE", accessToken },
  );
}

export function reportMessage(
  origin: string,
  accessToken: string,
  messageId: string,
  body: ReportMessageBody,
): Promise<MessageReport> {
  return apiRequest<MessageReport>(origin, `/v1/messages/${messageId}/report`, {
    method: "POST",
    accessToken,
    body,
  });
}

/** Gated on `chat.moderate` — forbidden for anyone else. */
export function listMessageReports(
  origin: string,
  accessToken: string,
  status?: "open" | "resolved",
): Promise<MessageReport[]> {
  return apiRequest<MessageReport[]>(origin, "/v1/message-reports", {
    accessToken,
    searchParams: { status },
  });
}

export function resolveMessageReport(
  origin: string,
  accessToken: string,
  reportId: string,
  body: ResolveReportBody,
): Promise<MessageReport> {
  return apiRequest<MessageReport>(origin, `/v1/message-reports/${reportId}/resolve`, {
    method: "POST",
    accessToken,
    body,
  });
}
