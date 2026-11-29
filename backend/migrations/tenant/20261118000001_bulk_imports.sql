-- Persisted reports for bulk CSV imports (student_import.rs, staff_import.rs;
-- Item 15, PROGRESS.md's own "Next up" #15).
--
-- Item 15's own investigation found that moving the *processing* itself onto
-- mlms_jobs/bins/workers is architecturally blocked without extracting
-- insert_student's/insert_staff's Access-, RBAC- and audit-dependent logic
-- into a shared library crate bins/workers could also depend on (today all
-- of it lives inside lms-api's own binary crate, which bins/workers has no
-- dependency on) -- too large and too risky a refactor to attempt blind,
-- given it touches account-creation security logic. See student_import.rs's
-- own module doc comment for the full reasoning.
--
-- This table instead closes the smaller, safely-reachable half of the same
-- gap: today, once an import's synchronous request/response completes, its
-- report -- exactly which rows failed and why -- is gone forever the moment
-- the client's connection drops or the tab closes, with no way to look it
-- up again. Every import (dry run or committed) now gets a durable,
-- re-fetchable row. Temporary passwords are never persisted here, even for
-- a committed import that did include them in its one-time HTTP response --
-- see the "shown once" guarantee on `StudentImportRow`/`ImportRow`'s own
-- `temporary_password` field, which this table must not weaken.

CREATE TABLE bulk_imports (
    id            uuid PRIMARY KEY,
    kind          text NOT NULL CHECK (kind IN ('student', 'staff')),
    dry_run       boolean NOT NULL,
    committed     boolean NOT NULL,
    submitted_by  uuid NOT NULL REFERENCES users (id),
    report        jsonb NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX bulk_imports_kind_created_at_idx ON bulk_imports (kind, created_at DESC);
