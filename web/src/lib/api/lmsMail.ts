import { apiRequest } from "./http";
import type { MailAdapter, MailMessage, MailSendResult, MailSummary } from "@/components/mail/types";

/**
 * Organisations' LMS mailboxes (`lms-api` `/v1/mail/*`,
 * docs/plans/0001-signup-admissions-mail.md §3.3), called from the browser
 * with the signed-in member's access token like every other console page.
 */

export type LmsMailbox = {
  id: string;
  address: string;
  display_name: string;
  /** `personal` or `shared`. */
  kind: string;
  permission: string | null;
  unread: number;
};

export type DirectoryEntry = { display_name: string; address: string };

export function myMailboxes(origin: string, accessToken: string): Promise<LmsMailbox[]> {
  return apiRequest<LmsMailbox[]>(origin, "/v1/mail/mailboxes", { accessToken });
}

export function mailUnreadCount(origin: string, accessToken: string): Promise<{ unread: number }> {
  return apiRequest<{ unread: number }>(origin, "/v1/mail/unread-count", { accessToken });
}

export function mailDirectory(origin: string, accessToken: string, q: string): Promise<DirectoryEntry[]> {
  return apiRequest<DirectoryEntry[]>(origin, "/v1/mail/directory", { accessToken, searchParams: { q } });
}

type ComposeResult = MailSendResult & { draft: boolean };

/** The shared mail UI's view of one LMS mailbox. */
export function lmsMailAdapter(origin: string, accessToken: string, mailbox: LmsMailbox): MailAdapter {
  const box = `/v1/mail/mailboxes/${mailbox.id}`;
  return {
    address: mailbox.address,
    supportsStar: true,
    supportsCc: true,
    folders: [
      { key: "inbox", label: "Inbox" },
      { key: "starred", label: "Starred" },
      { key: "sent", label: "Sent" },
      { key: "drafts", label: "Drafts" },
      { key: "trash", label: "Trash" },
    ],
    list: ({ folder, q, unread, before }) =>
      apiRequest<MailSummary[]>(origin, `${box}/messages`, {
        accessToken,
        searchParams: { folder, q, unread: unread ? "true" : undefined, before },
      }),
    read: (id) => apiRequest<MailMessage>(origin, `/v1/mail/messages/${id}`, { accessToken }),
    update: (id, patch) =>
      apiRequest<MailMessage>(origin, `/v1/mail/messages/${id}`, { method: "PATCH", accessToken, body: patch }),
    remove: (id) => apiRequest<void>(origin, `/v1/mail/messages/${id}`, { method: "DELETE", accessToken }),
    emptyTrash: async () =>
      (await apiRequest<{ deleted: number }>(origin, `${box}/trash`, { method: "DELETE", accessToken })).deleted,
    send: (draft) =>
      apiRequest<ComposeResult>(origin, `${box}/messages`, {
        method: "POST",
        accessToken,
        body: { ...draft, save_as_draft: false },
      }),
    saveDraft: async (draft) => {
      const saved = await apiRequest<ComposeResult>(origin, `${box}/messages`, {
        method: "POST",
        accessToken,
        body: { ...draft, save_as_draft: true },
      });
      return { id: saved.id };
    },
  };
}
