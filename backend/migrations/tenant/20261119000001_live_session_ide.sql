-- A live session's shared, integrated IDE: the host/co-host edits and
-- runs code against a sandboxed executor (`live_ide.rs`, self-hosted
-- Piston); everyone else who can view the session polls the same row
-- read-only, the same REST-not-pushed trade-off every other live-class
-- v2 feature here already accepts (see live_session_whiteboard_strokes
-- above). One row per session, upserted in place rather than appended --
-- there's only ever one "current" program, unlike the whiteboard's
-- append-only strokes.
CREATE TABLE live_session_ide_documents (
    session_id      uuid PRIMARY KEY REFERENCES live_sessions (id) ON DELETE CASCADE,
    language        text NOT NULL DEFAULT 'python'
                      CHECK (language IN ('c', 'cpp', 'python', 'java')),
    code            text NOT NULL DEFAULT '' CHECK (length(code) <= 65536),
    stdin           text NOT NULL DEFAULT '' CHECK (length(stdin) <= 65536),
    -- Populated together after a run; all null until the first one.
    last_stdout     text,
    last_stderr     text,
    last_exit_code  integer,
    last_run_at     timestamptz,
    updated_by      uuid REFERENCES users (id) ON DELETE SET NULL,
    updated_at      timestamptz NOT NULL DEFAULT now()
);
