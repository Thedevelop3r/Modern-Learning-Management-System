-- Custom domain onboarding (PLAN.md §4.8, ADR 0007): an organisation proves
-- ownership with a TXT record at `_modernlms-verify.{hostname}`. Active
-- domains are re-checked; repeated failures mark them `misconfigured`, which
-- stops serving them (guards against stale DNS pointing at us).

ALTER TABLE domains
    ADD COLUMN verification_token text,
    ADD COLUMN last_checked_at    timestamptz,
    -- Diagnostic shown to the organisation's admins after a failed check.
    ADD COLUMN check_error        text,
    ADD COLUMN failed_checks      integer NOT NULL DEFAULT 0;

-- gen_random_uuid() (built into Postgres core since v13) draws from a
-- cryptographically strong random source, unlike random(); a domain
-- ownership token must not be guessable.
UPDATE domains SET verification_token = 'mlms-' || replace(gen_random_uuid()::text, '-', '')
    WHERE verification_token IS NULL;
ALTER TABLE domains ALTER COLUMN verification_token SET NOT NULL;

CREATE INDEX domains_recheck_idx ON domains (status, last_checked_at);
