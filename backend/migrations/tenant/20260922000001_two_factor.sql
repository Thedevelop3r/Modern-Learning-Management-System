-- Two-factor authentication (PLAN.md §7.1): authenticator app secrets,
-- single-use recovery codes, and sign-ins waiting for their second factor.

CREATE TABLE user_totp (
    user_id         uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    -- Encrypted with the platform secrets key (see mlms-secrets).
    secret_sealed   text NOT NULL,
    -- NULL until the user proves their app shows the right codes.
    confirmed_at    timestamptz,
    -- The newest time step used, so a code works only once.
    last_used_step  bigint,
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE recovery_codes (
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- SHA-256 of the normalised code.
    code_hash  bytea NOT NULL,
    used_at    timestamptz,
    PRIMARY KEY (user_id, code_hash)
);

-- A password was right; the session starts once the second factor is given.
CREATE TABLE login_challenges (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash  bytea NOT NULL UNIQUE,
    user_agent  text,
    expires_at  timestamptz NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX login_challenges_user_id_idx ON login_challenges (user_id);
