-- Tenant database: signed-in sessions with rotating refresh tokens
-- (PLAN.md §7.1).
--
-- Access tokens name their session, so revoking a session signs that device
-- out on its next request. Refresh tokens are stored as SHA-256 hashes.

CREATE TABLE sessions (
    id              uuid PRIMARY KEY,
    user_id         uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- Hash of the refresh token that currently continues the session.
    refresh_hash    bytea NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_used_at    timestamptz NOT NULL DEFAULT now(),
    -- Moves forward on every refresh; an unused session lapses.
    expires_at      timestamptz NOT NULL,
    revoked_at      timestamptz,
    revoked_reason  text CHECK (revoked_reason IN (
        'logout', 'revoked', 'password_changed', 'password_reset', 'suspended', 'refresh_reused'
    )),
    user_agent      text CHECK (length(user_agent) <= 300)
);

CREATE UNIQUE INDEX sessions_refresh_hash_key ON sessions (refresh_hash);
CREATE INDEX sessions_user_live_idx ON sessions (user_id) WHERE revoked_at IS NULL;

-- Refresh tokens already exchanged. Presenting one again means someone kept
-- a copy, so its session is revoked.
CREATE TABLE used_refresh_tokens (
    hash        bytea PRIMARY KEY,
    session_id  uuid NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    used_at     timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX used_refresh_tokens_session_idx ON used_refresh_tokens (session_id);
