-- LMS mailboxes (docs/plans/0001-signup-admissions-mail.md §3.3): every
-- member's own address at `{slug}.mail.{platform_domain}`, plus shared
-- addresses such as `admissions@`, with real inboxes.

CREATE TABLE mailboxes (
    id           uuid PRIMARY KEY,
    -- Always lower case, `{local}@{slug}.mail.{platform_domain}`.
    address      text NOT NULL UNIQUE CHECK (address = lower(address) AND length(address) <= 254),
    display_name text NOT NULL CHECK (length(display_name) BETWEEN 1 AND 200),
    -- `personal`: one member's own. `shared`: read and sent from by everyone
    -- holding `permission` (admissions@ → admissions.review). `system`:
    -- send-only, for automatic mail (no-reply@).
    kind         text NOT NULL CHECK (kind IN ('personal', 'shared', 'system')),
    user_id      uuid UNIQUE REFERENCES users (id) ON DELETE CASCADE,
    permission   text,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'personal') = (user_id IS NOT NULL)),
    CHECK ((kind = 'shared') = (permission IS NOT NULL))
);

-- One row per message per mailbox: the sender's copy in `sent` (or
-- `drafts` until sent), each recipient's in `inbox`. Deleting one copy never
-- touches another mailbox's.
CREATE TABLE mail_messages (
    id              uuid PRIMARY KEY,
    mailbox_id      uuid NOT NULL REFERENCES mailboxes (id) ON DELETE CASCADE,
    folder          text NOT NULL CHECK (folder IN ('inbox', 'sent', 'drafts', 'trash')),
    -- Where a trashed message goes back to when restored.
    previous_folder text CHECK (previous_folder IN ('inbox', 'sent', 'drafts')),
    from_name       text,
    from_address    text NOT NULL,
    to_addresses    text[] NOT NULL DEFAULT '{}' CHECK (cardinality(to_addresses) <= 50),
    cc_addresses    text[] NOT NULL DEFAULT '{}' CHECK (cardinality(cc_addresses) <= 50),
    subject         text NOT NULL CHECK (length(subject) <= 200),
    body            text NOT NULL CHECK (length(body) <= 50000),
    -- The message in this same mailbox this one answers, if any.
    in_reply_to     uuid REFERENCES mail_messages (id) ON DELETE SET NULL,
    read_at         timestamptz,
    starred         boolean NOT NULL DEFAULT false,
    -- Who actually sent it, for shared mailboxes' sent copies.
    sent_by         uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CHECK ((folder = 'trash') = (previous_folder IS NOT NULL))
);

CREATE INDEX mail_messages_listing_idx ON mail_messages (mailbox_id, folder, created_at DESC, id DESC);
CREATE INDEX mail_messages_unread_idx ON mail_messages (mailbox_id) WHERE folder = 'inbox' AND read_at IS NULL;
CREATE INDEX mail_messages_starred_idx ON mail_messages (mailbox_id) WHERE starred;
-- Send-rate checks look at a mailbox's recent sent copies.
CREATE INDEX mail_messages_sent_recent_idx ON mail_messages (mailbox_id, created_at) WHERE folder = 'sent';
