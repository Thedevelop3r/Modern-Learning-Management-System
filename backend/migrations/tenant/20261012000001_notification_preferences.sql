-- Notification preferences (PLAN.md §9.10's own P1 bullet, alongside push
-- notifications and message moderation & reporting): per-kind opt-out for
-- the email and push channels. The in-app channel (`notifications`) is
-- never gated by this table -- it's this project's own read-later inbox,
-- the one channel every notification always leaves a record in.
--
-- No row for a (user_id, kind) pair means both channels stay on -- the
-- default every user starts with, so a user who has never visited their
-- notification settings gets exactly the behaviour this project always
-- had before this table existed.
CREATE TABLE notification_preferences (
    user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind      text NOT NULL CHECK (kind IN (
        'announcement', 'absence_alert', 'leave_decision',
        'assignment_reminder', 'class_reminder'
    )),
    email     boolean NOT NULL DEFAULT true,
    push      boolean NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, kind)
);
