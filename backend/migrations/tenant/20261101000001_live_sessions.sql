-- Live sessions as their own scheduled entity (PLAN.md §10.3's own session
-- flow: "Teacher creates/schedules a live session for a section (title,
-- time, ..., recording on/off, lobby on/off)"), replacing `live.rs`'s
-- previous "any room name, any active user, any time" always-open room for
-- a section's actual classes. `live.rs`'s own ad-hoc join endpoint is left
-- untouched for non-section rooms (e.g. a later staff meeting).
--
-- A session's own id doubles as its join room name (a UUID's lowercase hex
-- and hyphens already satisfy `is_valid_room_name`), so no separate room
-- column is needed.
CREATE TABLE live_sessions (
    id                  uuid PRIMARY KEY,
    section_id          uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    title               text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    starts_at           timestamptz NOT NULL,
    ends_at             timestamptz NOT NULL CHECK (ends_at > starts_at),
    recording_enabled   boolean NOT NULL DEFAULT false,
    lobby_enabled       boolean NOT NULL DEFAULT false,
    created_by          uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    created_at          timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX live_sessions_section_idx ON live_sessions (section_id, starts_at);
