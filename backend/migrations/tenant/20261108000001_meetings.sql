-- Staff and parent-teacher meetings as their own live-class type (PLAN.md
-- §9.6/§10's own "Staff meetings (non-class meetings), parent-teacher
-- meetings" clause): a scheduled, joinable room like `live_sessions`, but
-- for an explicit list of invited people rather than a course section's
-- enrolled students.

CREATE TABLE meetings (
    id                  uuid PRIMARY KEY,
    kind                text NOT NULL CHECK (kind IN ('staff', 'parent_teacher')),
    title               text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    starts_at           timestamptz NOT NULL,
    ends_at             timestamptz NOT NULL CHECK (ends_at > starts_at),
    recording_enabled   boolean NOT NULL DEFAULT false,
    notes               text,
    created_by          uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    created_at          timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX meetings_starts_at_idx ON meetings (starts_at);

-- The creator is always a row here too (inserted alongside the meeting),
-- so "who may join" is just "is this user invited" with no special case.
CREATE TABLE meeting_participants (
    meeting_id  uuid NOT NULL REFERENCES meetings (id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (meeting_id, user_id)
);

CREATE INDEX meeting_participants_user_idx ON meeting_participants (user_id);
