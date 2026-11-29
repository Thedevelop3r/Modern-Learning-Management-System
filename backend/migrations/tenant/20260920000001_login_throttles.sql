-- Sign-in lockout (PLAN.md §13.1). Keyed by the login name as typed
-- (normalised), whether or not an account has it, so a lockout never reveals
-- which accounts exist.

CREATE TABLE login_throttles (
    login            text PRIMARY KEY,
    -- Consecutive failures within the lockout window.
    failures         integer NOT NULL,
    last_failure_at  timestamptz NOT NULL,
    locked_until     timestamptz
);

CREATE INDEX login_throttles_last_failure_at_idx ON login_throttles (last_failure_at);
