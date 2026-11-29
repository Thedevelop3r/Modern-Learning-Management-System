-- Tenant database: programs, admitted students and their guardians
-- (PLAN.md §7.1, §8, §9.3).

-- Young students often have no email address and sign in with a username.
ALTER TABLE users ALTER COLUMN email DROP NOT NULL;

-- Students under this age need a guardian whose consent the school recorded.
ALTER TABLE organization_profile
    ADD COLUMN age_of_majority smallint NOT NULL DEFAULT 18
        CHECK (age_of_majority BETWEEN 14 AND 21);

ALTER TABLE account_templates DROP CONSTRAINT account_templates_subject_check;
ALTER TABLE account_templates ADD CONSTRAINT account_templates_subject_check
    CHECK (subject IN ('staff', 'student', 'guardian'));

INSERT INTO account_templates (subject, id_pattern, username_pattern) VALUES
    ('guardian', 'G{YY}{SEQ:5}', '{first}.{last}{n?}');

-- What students are admitted to: a degree, a diploma or a school grade.
-- Programs without a department are organisation-wide.
CREATE TABLE programs (
    id             uuid PRIMARY KEY,
    department_id  uuid REFERENCES departments (id) ON DELETE RESTRICT,
    code           text NOT NULL CHECK (code ~ '^[A-Z0-9][A-Z0-9-]{0,15}$'),
    name           text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX programs_code_key ON programs (code);
CREATE INDEX programs_department_idx ON programs (department_id);

CREATE TABLE students (
    user_id        uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    student_id     text NOT NULL,
    first_name     text NOT NULL CHECK (length(first_name) BETWEEN 1 AND 100),
    last_name      text NOT NULL DEFAULT '' CHECK (length(last_name) <= 100),
    date_of_birth  date,
    campus_id      uuid REFERENCES campuses (id) ON DELETE RESTRICT,
    department_id  uuid REFERENCES departments (id) ON DELETE RESTRICT,
    program_id     uuid REFERENCES programs (id) ON DELETE RESTRICT,
    -- Standing with the institution; the account's own status is on users.
    status         text NOT NULL DEFAULT 'active'
        CHECK (status IN ('active', 'graduated', 'withdrawn')),
    admitted_on    date NOT NULL DEFAULT current_date,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX students_student_id_key ON students (student_id);
CREATE INDEX students_campus_idx ON students (campus_id);
CREATE INDEX students_department_idx ON students (department_id);
CREATE INDEX students_program_idx ON students (program_id);

CREATE TABLE guardians (
    user_id      uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    guardian_id  text NOT NULL,
    first_name   text NOT NULL CHECK (length(first_name) BETWEEN 1 AND 100),
    last_name    text NOT NULL DEFAULT '' CHECK (length(last_name) <= 100),
    -- Digits with an optional leading +, formatting removed.
    phone        text CHECK (phone ~ '^\+?[0-9]{6,15}$'),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX guardians_guardian_id_key ON guardians (guardian_id);
CREATE INDEX guardians_phone_idx ON guardians (phone);

CREATE TABLE student_guardians (
    student_user_id      uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    guardian_user_id     uuid NOT NULL REFERENCES guardians (user_id) ON DELETE CASCADE,
    relationship         text NOT NULL CHECK (length(relationship) BETWEEN 1 AND 50),
    -- When the school recorded the guardian's consent, and who recorded it.
    consent_recorded_at  timestamptz,
    consent_recorded_by  uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at           timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (student_user_id, guardian_user_id)
);

CREATE INDEX student_guardians_guardian_idx ON student_guardians (guardian_user_id);
