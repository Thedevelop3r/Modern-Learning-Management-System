-- Signup email verification (PLAN.md §4.5): an organisation waits in
-- `pending_verification` until its first admin proves their address; only
-- then is the provisioning job queued.

ALTER TABLE organizations DROP CONSTRAINT organizations_status_check;
ALTER TABLE organizations ADD CONSTRAINT organizations_status_check
    CHECK (status IN ('pending_verification', 'provisioning', 'active', 'suspended', 'failed'));
ALTER TABLE organizations ALTER COLUMN status SET DEFAULT 'pending_verification';

CREATE TABLE signup_verifications (
    tenant_id     uuid PRIMARY KEY REFERENCES organizations (id) ON DELETE CASCADE,
    email         text NOT NULL,
    -- SHA-256 of the emailed token; the token itself is never stored.
    token_hash    bytea NOT NULL UNIQUE,
    -- The provisioning job payload (first admin's name, email, password hash),
    -- queued once the address is verified.
    payload       jsonb NOT NULL,
    expires_at    timestamptz NOT NULL,
    last_sent_at  timestamptz NOT NULL DEFAULT now(),
    send_count    integer NOT NULL DEFAULT 1,
    created_at    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX signup_verifications_expires_at_idx ON signup_verifications (expires_at);
