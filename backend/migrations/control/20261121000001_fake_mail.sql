-- Development fake inboxes (docs/plans/0001-signup-admissions-mail.md §3.2):
-- mailboxes this platform makes up on request so signup, verification and
-- sign-in emails can be read without a real address. Platform-wide, not per
-- organisation: one fake inbox can apply to any number of organisations.
-- Mail to them is stored here and never leaves the platform.
CREATE TABLE fake_mailboxes (
    id              uuid PRIMARY KEY,
    -- Always lower case; `{name}.{4 random}@{fake_mail.domain}`.
    address         text NOT NULL UNIQUE CHECK (address = lower(address) AND length(address) <= 254),
    display_name    text NOT NULL CHECK (length(display_name) BETWEEN 1 AND 200),
    password_hash   text NOT NULL,
    -- What asked for it: an applicant on an organisation's portal, an
    -- organisation's signup, or someone on the fake inbox page directly.
    created_via     text NOT NULL CHECK (created_via IN ('portal', 'org_signup', 'direct')),
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_sign_in_at timestamptz
);

-- One row per message per mailbox: a sent copy in the sender's `sent`, a
-- received copy in each recipient's `inbox`. Deleting one copy never touches
-- another mailbox's.
CREATE TABLE fake_mail_messages (
    id              uuid PRIMARY KEY,
    mailbox_id      uuid NOT NULL REFERENCES fake_mailboxes (id) ON DELETE CASCADE,
    folder          text NOT NULL CHECK (folder IN ('inbox', 'sent', 'trash')),
    -- Where a trashed message goes back to when restored.
    previous_folder text CHECK (previous_folder IN ('inbox', 'sent')),
    from_name       text,
    from_address    text NOT NULL,
    to_addresses    text[] NOT NULL CHECK (cardinality(to_addresses) BETWEEN 1 AND 50),
    subject         text NOT NULL CHECK (length(subject) <= 200),
    body            text NOT NULL CHECK (length(body) <= 50000),
    -- The message in this same mailbox this one answers, if any.
    in_reply_to     uuid REFERENCES fake_mail_messages (id) ON DELETE SET NULL,
    read_at         timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CHECK ((folder = 'trash') = (previous_folder IS NOT NULL))
);

CREATE INDEX fake_mail_messages_listing_idx
    ON fake_mail_messages (mailbox_id, folder, created_at DESC, id DESC);
CREATE INDEX fake_mail_messages_unread_idx
    ON fake_mail_messages (mailbox_id) WHERE folder = 'inbox' AND read_at IS NULL;
