-- Message moderation & reporting (PLAN.md §9.10's own P1 bullet, the
-- other half of "Direct & group chat" -- now that direct chat exists,
-- this closes the bullet's own next clause). Any participant of a
-- conversation may report one of its messages; the message's own body,
-- sender and conversation are snapshotted onto the report at that moment,
-- so a moderator can still review it even after the message itself is
-- removed. Reviewed by whoever holds the new `chat.moderate` permission
-- -- deliberately a new, `admin`-only permission (not department-scoped
-- like `leave.manage`): reading someone else's private conversation is a
-- different, more centralised kind of trust than reviewing a leave
-- request or marking attendance.
CREATE TABLE message_reports (
    id               uuid PRIMARY KEY,
    message_id       uuid REFERENCES messages (id) ON DELETE SET NULL,
    conversation_id  uuid NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    reporter_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    sender_user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    message_body     text NOT NULL,
    reason           text NOT NULL CHECK (length(reason) BETWEEN 1 AND 500),
    status           text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'resolved')),
    action_taken     text CHECK (action_taken IN ('dismissed', 'message_deleted')),
    resolved_by      uuid REFERENCES users (id) ON DELETE SET NULL,
    resolved_at      timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX message_reports_status_idx ON message_reports (status, created_at);

UPDATE roles SET permissions = permissions || '{chat.moderate}', updated_at = now()
    WHERE key = 'admin' AND system
    AND NOT ('chat.moderate' = ANY(permissions));
