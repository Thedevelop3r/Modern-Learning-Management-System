-- Control database: platform staff accounts (PLAN.md §9.13). Separate from
-- tenant users entirely: platform staff are not scoped to an organisation and
-- sign in with their own tokens (mlms_auth::PlatformTokenKeys).

CREATE TABLE platform_staff (
    id              uuid PRIMARY KEY,
    email           text NOT NULL UNIQUE,
    display_name    text NOT NULL,
    password_hash   text NOT NULL,
    -- Set when another staff member created this account with a temporary
    -- password; other endpoints refuse requests until it is changed.
    must_change_password  boolean NOT NULL DEFAULT false,
    status          text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended')),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE platform_sessions (
    id              uuid PRIMARY KEY,
    staff_id        uuid NOT NULL REFERENCES platform_staff (id) ON DELETE CASCADE,
    refresh_hash    bytea NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_used_at    timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL,
    revoked_at      timestamptz,
    revoked_reason  text CHECK (revoked_reason IN (
        'logout', 'revoked', 'password_changed', 'suspended', 'refresh_reused'
    )),
    user_agent      text CHECK (length(user_agent) <= 300)
);

CREATE UNIQUE INDEX platform_sessions_refresh_hash_key ON platform_sessions (refresh_hash);
CREATE INDEX platform_sessions_staff_live_idx ON platform_sessions (staff_id) WHERE revoked_at IS NULL;

CREATE TABLE platform_used_refresh_tokens (
    hash        bytea PRIMARY KEY,
    session_id  uuid NOT NULL REFERENCES platform_sessions (id) ON DELETE CASCADE,
    used_at     timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX platform_used_refresh_tokens_session_idx ON platform_used_refresh_tokens (session_id);

-- Sign-in lockout, same shape as the tenant `login_throttles` (PLAN.md §13.1).
CREATE TABLE platform_login_throttles (
    login            text PRIMARY KEY,
    failures         integer NOT NULL,
    last_failure_at  timestamptz NOT NULL,
    locked_until     timestamptz
);

CREATE INDEX platform_login_throttles_last_failure_at_idx ON platform_login_throttles (last_failure_at);

-- Actions taken from the console, e.g. suspending an organisation.
CREATE TABLE platform_audit_log (
    id              uuid PRIMARY KEY,
    occurred_at     timestamptz NOT NULL DEFAULT now(),
    staff_id        uuid REFERENCES platform_staff (id) ON DELETE SET NULL,
    action          text NOT NULL,
    target_type     text NOT NULL,
    target_id       text NOT NULL,
    details         jsonb NOT NULL DEFAULT '{}'::jsonb
);

CREATE INDEX platform_audit_log_occurred_at_idx ON platform_audit_log (occurred_at DESC, id DESC);
