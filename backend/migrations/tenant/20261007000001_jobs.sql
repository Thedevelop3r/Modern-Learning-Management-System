-- Generic per-tenant background job queue (PLAN.md §5.4, `mlms-jobs`).
-- Every deferred/scheduled unit of work — starting with assignment
-- due-date reminders (`bins/workers`) — lands here, one row per job, with
-- the same claim-and-lease shape the provisioner's own `provisioning_jobs`
-- (control database) already established.

CREATE TABLE jobs (
    id            uuid PRIMARY KEY,
    kind          text NOT NULL,
    payload       jsonb NOT NULL DEFAULT '{}'::jsonb,
    -- Unique per kind when set, so a scheduler that runs every tick doesn't
    -- double-enqueue the same deferred work before the first one fires.
    dedupe_key    text,
    status        text NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'running', 'succeeded', 'failed')),
    attempts      integer NOT NULL DEFAULT 0,
    last_error    text,
    run_at        timestamptz NOT NULL DEFAULT now(),
    locked_until  timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX jobs_kind_dedupe_key_key ON jobs (kind, dedupe_key) WHERE dedupe_key IS NOT NULL;
CREATE INDEX jobs_claim_idx ON jobs (kind, status, run_at);
