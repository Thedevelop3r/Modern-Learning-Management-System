"use client";

import { apiRequest } from "@/lib/api/http";
import type { FakeMailbox, FakeMailMe, FakeMailStatus, NewFakeMailbox } from "@/lib/api/fakeMail";
import type { MailAdapter, MailMessage, MailSendResult, MailSummary } from "@/components/mail/types";

/**
 * Browser-side calls for the development fake inbox, all through this
 * app's own `/api/fake-mail*` routes: the session token stays in an
 * httpOnly cookie on this origin.
 */
function self(): string {
  return window.location.origin;
}

export function getFakeMailStatus(): Promise<FakeMailStatus> {
  return apiRequest<FakeMailStatus>(self(), "/api/fake-mail/status");
}

export function createInbox(displayName: string): Promise<NewFakeMailbox> {
  return apiRequest<NewFakeMailbox>(self(), "/api/fake-mail/mailboxes", {
    method: "POST",
    body: { display_name: displayName },
  });
}

export function signInToInbox(address: string, password: string): Promise<{ mailbox: FakeMailbox }> {
  return apiRequest<{ mailbox: FakeMailbox }>(self(), "/api/fake-mail-auth/login", {
    method: "POST",
    body: { address, password },
  });
}

export function signOutOfInbox(): Promise<void> {
  return apiRequest<void>(self(), "/api/fake-mail-auth/logout", { method: "POST" });
}

const PROXY = "/api/fake-mail/proxy";

export function fakeInboxMe(): Promise<FakeMailMe> {
  return apiRequest<FakeMailMe>(self(), `${PROXY}/me`);
}

/** The shared mail UI's view of the signed-in fake inbox. */
export function fakeMailAdapter(address: string): MailAdapter {
  return {
    address,
    folders: [
      { key: "inbox", label: "Inbox" },
      { key: "sent", label: "Sent" },
      { key: "trash", label: "Trash" },
    ],
    list: ({ folder, q, unread, before }) =>
      apiRequest<MailSummary[]>(self(), `${PROXY}/messages`, {
        searchParams: { folder, q, unread: unread ? "true" : undefined, before },
      }),
    read: (id) => apiRequest<MailMessage>(self(), `${PROXY}/messages/${id}`),
    update: (id, patch) =>
      apiRequest<MailMessage>(self(), `${PROXY}/messages/${id}`, { method: "PATCH", body: patch }),
    remove: (id) => apiRequest<void>(self(), `${PROXY}/messages/${id}`, { method: "DELETE" }),
    emptyTrash: async () =>
      (await apiRequest<{ deleted: number }>(self(), `${PROXY}/trash`, { method: "DELETE" })).deleted,
    send: (draft) =>
      apiRequest<MailSendResult>(self(), `${PROXY}/messages`, { method: "POST", body: draft }),
  };
}
