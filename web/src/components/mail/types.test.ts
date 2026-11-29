import { describe, expect, it } from "vitest";
import { isProxiedFakeMailPath } from "@/lib/api/fakeMail";
import { parseAddresses, prefixedSubject, quoted, replyAllRecipients, type MailMessage } from "./types";

const MESSAGE: MailMessage = {
  id: "m1",
  folder: "inbox",
  from_name: "Admissions",
  from_address: "admissions@lgs.mail.modernlms.localhost",
  to_addresses: ["ayesha.k7f2@fakemail.localhost", "omar.x9qa@fakemail.localhost"],
  subject: "Re: Your application",
  body: "Welcome!\nSee you on Monday.",
  in_reply_to: null,
  read: true,
  created_at: "2026-10-24T10:00:00Z",
};

describe("mail helpers", () => {
  it("prefixes subjects without stacking", () => {
    expect(prefixedSubject("Re", "Hello")).toBe("Re: Hello");
    expect(prefixedSubject("Re", "Re: RE:  Hello")).toBe("Re: Hello");
    expect(prefixedSubject("Fwd", "Re: Fw: Hello")).toBe("Fwd: Hello");
    expect(prefixedSubject("Re", "")).toBe("Re: (no subject)");
  });

  it("quotes every line of the original", () => {
    expect(quoted(MESSAGE, "On Monday, Admissions wrote:")).toBe(
      "\n\nOn Monday, Admissions wrote:\n> Welcome!\n> See you on Monday.",
    );
  });

  it("splits typed addresses and drops duplicates", () => {
    expect(parseAddresses(" a@x.pk, b@x.pk;c@x.pk  A@X.pk\n")).toEqual(["a@x.pk", "b@x.pk", "c@x.pk"]);
    expect(parseAddresses("  ")).toEqual([]);
  });

  it("replies to everyone but this mailbox", () => {
    expect(replyAllRecipients(MESSAGE, "Ayesha.K7F2@fakemail.localhost")).toEqual([
      "admissions@lgs.mail.modernlms.localhost",
      "omar.x9qa@fakemail.localhost",
    ]);
  });
});

describe("fake mail proxy paths", () => {
  it("forwards only the inbox's own endpoints", () => {
    for (const ok of ["me", "trash", "messages", "messages/0192f0c4-7d1a-7b3e-9a10-123456789abc"]) {
      expect(isProxiedFakeMailPath(ok)).toBe(true);
    }
    for (const bad of ["mailboxes", "auth/login", "status", "messages/../me", "messages/x", "me/extra", ""]) {
      expect(isProxiedFakeMailPath(bad)).toBe(false);
    }
  });
});
