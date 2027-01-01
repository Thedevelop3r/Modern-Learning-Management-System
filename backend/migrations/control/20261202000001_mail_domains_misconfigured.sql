-- Allow verified sending domains to transition to `misconfigured` on failed
-- periodic rechecks, matching custom domains' `domains` table lifecycle.
ALTER TABLE mail_domains
    DROP CONSTRAINT IF EXISTS mail_domains_status_check;

ALTER TABLE mail_domains
    ADD CONSTRAINT mail_domains_status_check
    CHECK (status IN ('pending_verification', 'verified', 'failed', 'misconfigured'));

ALTER TABLE mail_domains
    ADD COLUMN IF NOT EXISTS failed_checks integer NOT NULL DEFAULT 0;
