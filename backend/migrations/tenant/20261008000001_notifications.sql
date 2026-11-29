-- In-app notifications (PLAN.md §9.10's "in-app + email + push" bullet):
-- until now the "in-app" channel was just the existing unread-announcements
-- list. One row per recipient, unlike announcements (which broadcast to a
-- scope and read-track via a separate join table) — a notification is
-- already personal, so its own `read_at` is enough.
CREATE TABLE notifications (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title       text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    body        text NOT NULL CHECK (length(body) BETWEEN 1 AND 2000),
    read_at     timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX notifications_user_idx ON notifications (user_id, created_at DESC);
