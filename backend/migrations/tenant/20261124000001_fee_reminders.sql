-- Per-organisation fee reminder schedule and notification preference kind.
CREATE TABLE fee_reminder_settings (
    singleton                  boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    enabled                    boolean NOT NULL DEFAULT false,
    days_before_due            integer[] NOT NULL DEFAULT ARRAY[7, 1],
    remind_overdue_every_days  integer NOT NULL DEFAULT 7
        CHECK (remind_overdue_every_days BETWEEN 1 AND 90),
    updated_at                 timestamptz NOT NULL DEFAULT now()
);

INSERT INTO fee_reminder_settings (singleton) VALUES (true) ON CONFLICT DO NOTHING;

ALTER TABLE notification_preferences
    DROP CONSTRAINT IF EXISTS notification_preferences_kind_check;

ALTER TABLE notification_preferences
    ADD CONSTRAINT notification_preferences_kind_check CHECK (kind IN (
        'announcement',
        'absence_alert',
        'leave_decision',
        'assignment_reminder',
        'class_reminder',
        'message',
        'meeting_reminder',
        'fee_reminder'
    ));
