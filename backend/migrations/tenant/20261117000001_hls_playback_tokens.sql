CREATE TABLE lesson_video_playback_sessions (
    token                   uuid PRIMARY KEY,
    lesson_id               uuid NOT NULL REFERENCES lessons (id) ON DELETE CASCADE,
    user_id                 uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    may_view_unpublished    boolean NOT NULL DEFAULT false,
    expires_at              timestamptz NOT NULL
);

CREATE INDEX lesson_video_playback_sessions_expiry_idx
    ON lesson_video_playback_sessions (expires_at);
