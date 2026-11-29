/**
 * What the shared mail UI (`MailClient`) needs from a mailbox backend. The
 * development fake inbox (`/fake-email`) implements it now; organisations'
 * LMS mailboxes implement the same shape later
 * (docs/plans/0001-signup-admissions-mail.md §3.3), adding drafts and stars.
 */

export type MailFolderKey = "inbox" | "sent" | "drafts" | "trash" | "starred";

export type MailSummary = {
  id: string;
  folder: string;
  from_name: string | null;
  from_address: string;
  to_addresses: string[];
  cc_addresses?: string[];
  subject: string;
  snippet: string;
  read: boolean;
  starred?: boolean;
  created_at: string;
};

export type MailMessage = Omit<MailSummary, "snippet"> & {
  body: string;
  in_reply_to: string | null;
};

export type MailListParams = {
  folder: MailFolderKey;
  q?: string;
  unread?: boolean;
  before?: string;
};

export type MailPatch = {
  read?: boolean;
  /** `trash` moves to the trash; any other folder restores from it. */
  folder?: MailFolderKey;
  starred?: boolean;
};

export type MailDraft = {
  to: string[];
  cc?: string[];
  subject: string;
  body: string;
  in_reply_to?: string | null;
  /** The saved draft this continues, if any. */
  draft_id?: string | null;
};

export type MailDelivery = { to: string; delivered: boolean; error: string | null };
export type MailSendResult = { id: string; deliveries: MailDelivery[] };

export type MailAdapter = {
  /** Folders to offer, in order. */
  folders: { key: MailFolderKey; label: string }[];
  /** This mailbox's own address, for reply-all and "me" labels. */
  address: string;
  list(params: MailListParams): Promise<MailSummary[]>;
  read(id: string): Promise<MailMessage>;
  update(id: string, patch: MailPatch): Promise<MailMessage>;
  remove(id: string): Promise<void>;
  emptyTrash(): Promise<number>;
  send(draft: MailDraft): Promise<MailSendResult>;
  /** Saves (or updates) a draft; offered in the compose dialog when present. */
  saveDraft?: (draft: MailDraft) => Promise<{ id: string }>;
  /** Shows a star toggle when the backend keeps stars. */
  supportsStar?: boolean;
  /** Shows a Cc field when the backend keeps Cc. */
  supportsCc?: boolean;
};

/** "Re: x" / "Fwd: x", without stacking prefixes. */
export function prefixedSubject(prefix: "Re" | "Fwd", subject: string): string {
  const base = subject.replace(/^((re|fwd?)\s*:\s*)+/i, "").trim();
  return `${prefix}: ${base || "(no subject)"}`;
}

/** The original message, quoted under a reply or forward. */
export function quoted(message: MailMessage, intro: string): string {
  const lines = message.body.split("\n").map((line) => `> ${line}`);
  return `\n\n${intro}\n${lines.join("\n")}`;
}

/** Addresses typed into a "To" field: split on commas, semicolons and whitespace. */
export function parseAddresses(value: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of value.split(/[\s,;]+/)) {
    const address = part.trim();
    const key = address.toLowerCase();
    if (address && !seen.has(key)) {
      seen.add(key);
      out.push(address);
    }
  }
  return out;
}

/** Who a reply-all goes to: the sender and every recipient except this mailbox. */
export function replyAllRecipients(message: MailMessage, self: string): string[] {
  const me = self.toLowerCase();
  return parseAddresses([message.from_address, ...message.to_addresses].join(",")).filter(
    (address) => address.toLowerCase() !== me,
  );
}

/** Who a reply-all copies: the original Cc, minus this mailbox and anyone already in To. */
export function replyAllCc(message: MailMessage, self: string): string[] {
  const exclude = new Set([self, ...replyAllRecipients(message, self)].map((a) => a.toLowerCase()));
  return parseAddresses((message.cc_addresses ?? []).join(",")).filter((a) => !exclude.has(a.toLowerCase()));
}
