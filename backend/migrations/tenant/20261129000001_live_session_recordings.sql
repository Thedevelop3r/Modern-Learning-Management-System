-- Per-session recording state for live classes with `recording_enabled = true`.
CREATE TABLE live_session_recordings (
    session_id    UUID PRIMARY KEY REFERENCES live_sessions(id) ON DELETE CASCADE,
    status        TEXT NOT NULL CHECK (status IN ('pending', 'recording', 'ready', 'failed')),
    manifest_key  TEXT,
    duration_secs INTEGER,
    error         TEXT,
    started_at    TIMESTAMPTZ,
    completed_at  TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
