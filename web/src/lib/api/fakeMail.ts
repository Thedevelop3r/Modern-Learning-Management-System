import { apiRequest } from "./http";

/**
 * `platform-api`'s development fake inboxes (`/v1/fake-mail/*`,
 * docs/plans/0001-signup-admissions-mail.md §3.2). Called only from this
 * app's own server routes: the session token lives in an httpOnly cookie
 * and never reaches browser code.
 */

export type FakeMailbox = {
  id: string;
  address: string;
  display_name: string;
  created_at: string;
};

/** A newly created inbox with its generated password, shown once. */
export type NewFakeMailbox = {
  id: string;
  address: string;
  display_name: string;
  password: string;
};

export type FakeMailSession = {
  access_token: string;
  token_type: string;
  expires_in: number;
  mailbox: FakeMailbox;
};

export type FakeMailMe = FakeMailbox & { unread: number };

export type FakeMailStatus = { enabled: boolean; domain: string | null };

export function fakeMailStatus(origin: string): Promise<FakeMailStatus> {
  return apiRequest<FakeMailStatus>(origin, "/v1/fake-mail/status");
}

export function createFakeMailbox(origin: string, displayName: string): Promise<NewFakeMailbox> {
  return apiRequest<NewFakeMailbox>(origin, "/v1/fake-mail/mailboxes", {
    method: "POST",
    body: { display_name: displayName },
  });
}

export function fakeMailLogin(origin: string, address: string, password: string): Promise<FakeMailSession> {
  return apiRequest<FakeMailSession>(origin, "/v1/fake-mail/auth/login", {
    method: "POST",
    body: { address, password },
  });
}

/** Paths under `/v1/fake-mail/` a signed-in inbox may reach through this app's proxy. */
export function isProxiedFakeMailPath(path: string): boolean {
  return /^(me|trash|messages(\/[0-9a-f-]{36})?)$/.test(path);
}
