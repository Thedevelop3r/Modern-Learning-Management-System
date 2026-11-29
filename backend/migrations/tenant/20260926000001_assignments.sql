-- Tenant database: assignments, file/text submissions and their grading
-- (PLAN.md §9.7's P0 scope: instructions, attachments, due dates, late
-- policy, submissions, marks and feedback). Quizzes with auto-grading and
-- rubric-annotated feedback are a later addition; this is plain point
-- scoring. Attaches to the section, like enrolment, the timetable, course
-- content and attendance (see 20260925000001_enrollment_and_content.sql's
-- comment).

CREATE TABLE assignments (
    id            uuid PRIMARY KEY,
    section_id    uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    title         text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    instructions  text,
    due_at        timestamptz,
    max_points    numeric(6, 2) NOT NULL DEFAULT 100 CHECK (max_points > 0),
    -- A late submission is still accepted (and flagged) when true; refused
    -- past due_at when false. Meaningless with no due_at.
    allow_late    boolean NOT NULL DEFAULT true,
    published     boolean NOT NULL DEFAULT true,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX assignments_section_idx ON assignments (section_id);

-- One row per student per assignment; a resubmission overwrites it in
-- place (and clears any existing grade — the grade was for the old
-- content). Object key layout mirrors lessons':
-- `sections/{section_id}/submissions/{assignment_id}/{student_user_id}/{file_name}`.
CREATE TABLE assignment_submissions (
    id                uuid PRIMARY KEY,
    assignment_id     uuid NOT NULL REFERENCES assignments (id) ON DELETE CASCADE,
    student_user_id   uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    text_response     text,
    storage_key       text,
    file_name         text,
    file_size         bigint,
    content_type      text,
    submitted_at      timestamptz NOT NULL DEFAULT now(),
    late              boolean NOT NULL DEFAULT false,
    score             numeric(6, 2),
    feedback          text,
    graded_by         uuid REFERENCES users (id) ON DELETE SET NULL,
    graded_at         timestamptz,
    CHECK (text_response IS NOT NULL OR storage_key IS NOT NULL),
    CHECK (score IS NULL OR score >= 0)
);

CREATE UNIQUE INDEX assignment_submissions_key ON assignment_submissions (assignment_id, student_user_id);
CREATE INDEX assignment_submissions_student_idx ON assignment_submissions (student_user_id);
