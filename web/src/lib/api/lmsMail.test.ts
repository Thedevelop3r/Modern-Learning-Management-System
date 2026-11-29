import { afterEach, describe, expect, it, vi } from "vitest";
import { replyAllCc, type MailMessage } from "@/components/mail/types";
import { lmsMailAdapter, myMailboxes } from "./lmsMail";

const MAILBOX = {
  id: "mb-1",
  address: "zoya@lgs.mail.modernlms.localhost",
  display_name: "Zoya",
  kind: "personal",
  permission: null,
  unread: 0,
};

describe("lms mail api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists mailboxes with the member's token", async () => {
    const fetchMock = vi.fn().mockImplementation(async () => new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);
    await myMailboxes("http://lgs.test", "tok");
    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://lgs.test/v1/mail/mailboxes");
    expect(init.headers.Authorization).toBe("Bearer tok");
  });

  it("lists, sends and saves drafts against one mailbox", async () => {
    const fetchMock = vi.fn().mockImplementation(async () => new Response('{"id":"m1","draft":true,"deliveries":[]}', { status: 201 }));
    vi.stubGlobal("fetch", fetchMock);
    const adapter = lmsMailAdapter("http://lgs.test", "tok", MAILBOX);

    expect(adapter.folders.map((f) => f.key)).toEqual(["inbox", "starred", "sent", "drafts", "trash"]);
    expect(adapter.supportsCc).toBe(true);
    await adapter.list({ folder: "starred", q: "fee", unread: true });
    await adapter.send({ to: ["a@x.pk"], cc: ["b@x.pk"], subject: "Hi", body: "Yo", draft_id: "d1" });
    const saved = await adapter.saveDraft!({ to: [], subject: "", body: "half" });

    expect(String(fetchMock.mock.calls[0][0])).toBe(
      "http://lgs.test/v1/mail/mailboxes/mb-1/messages?folder=starred&q=fee&unread=true",
    );
    expect(JSON.parse(fetchMock.mock.calls[1][1].body)).toEqual({
      to: ["a@x.pk"],
      cc: ["b@x.pk"],
      subject: "Hi",
      body: "Yo",
      draft_id: "d1",
      save_as_draft: false,
    });
    expect(JSON.parse(fetchMock.mock.calls[2][1].body).save_as_draft).toBe(true);
    expect(saved).toEqual({ id: "m1" });
  });
});

describe("reply-all cc", () => {
  it("keeps the original cc minus me and anyone already in to", () => {
    const message: MailMessage = {
      id: "m",
      folder: "inbox",
      from_name: null,
      from_address: "owner@lgs.mail.x",
      to_addresses: ["me@lgs.mail.x", "tariq@lgs.mail.x"],
      cc_addresses: ["ME@lgs.mail.x", "parent@example.com", "tariq@lgs.mail.x"],
      subject: "s",
      body: "b",
      in_reply_to: null,
      read: true,
      created_at: "2026-10-24T00:00:00Z",
    };
    expect(replyAllCc(message, "me@lgs.mail.x")).toEqual(["parent@example.com"]);
  });
});
