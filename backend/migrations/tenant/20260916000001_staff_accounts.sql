-- Tenant database: staff accounts, account templates and gap-free counters
-- (PLAN.md §7.2, §9.2).

-- One row: organisation-level values used by templates.
CREATE TABLE organization_profile (
    singleton   boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    -- `{ORG}` in templates.
    code        text CHECK (code ~ '^[A-Z0-9][A-Z0-9-]{0,15}$'),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

INSERT INTO organization_profile DEFAULT VALUES;

ALTER TABLE users
    ADD COLUMN username text CHECK (username ~ '^[a-z0-9][a-z0-9._-]{2,63}$'),
    ADD COLUMN must_change_password boolean NOT NULL DEFAULT false;

CREATE UNIQUE INDEX users_username_key ON users (username);

-- ID, username and email patterns per kind of account (`mlms-idtemplate`).
CREATE TABLE account_templates (
    subject           text PRIMARY KEY CHECK (subject IN ('staff', 'student')),
    id_pattern        text NOT NULL,
    username_pattern  text NOT NULL,
    -- NULL: an email address is entered for each account.
    email_pattern     text,
    updated_at        timestamptz NOT NULL DEFAULT now()
);

INSERT INTO account_templates (subject, id_pattern, username_pattern) VALUES
    ('staff', 'STF-{YYYY}-{SEQ:4}', '{first}.{last}{n?}'),
    ('student', '{YY}{SEQ:5}', '{first}.{last}{n?}');

-- Sequence counters keyed by the template rendered without its sequence
-- (e.g. `staff:GHS-SCI-2026-{SEQ}`). Incremented in the transaction that
-- creates the account, so a rolled-back account leaves no gap.
CREATE TABLE id_counters (
    key         text PRIMARY KEY,
    value       bigint NOT NULL CHECK (value > 0),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE staff (
    user_id        uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    staff_id       text NOT NULL,
    first_name     text NOT NULL CHECK (length(first_name) BETWEEN 1 AND 100),
    last_name      text NOT NULL DEFAULT '' CHECK (length(last_name) <= 100),
    job_title      text CHECK (length(job_title) <= 100),
    campus_id      uuid REFERENCES campuses (id) ON DELETE RESTRICT,
    department_id  uuid REFERENCES departments (id) ON DELETE RESTRICT,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX staff_staff_id_key ON staff (staff_id);
CREATE INDEX staff_campus_idx ON staff (campus_id);
CREATE INDEX staff_department_idx ON staff (department_id);
