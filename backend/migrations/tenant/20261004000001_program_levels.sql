-- Promotion/progression rules (PLAN.md §9.8's own separate bullet from
-- calculation formulas): a program's students move through an ordered
-- sequence of levels ("Year 1" -> "Year 2", or "Grade 9" -> "Grade 10"),
-- each with configurable pass/probation/distinction thresholds evaluated
-- against a student's cumulative GPA.

CREATE TABLE program_levels (
    id          uuid PRIMARY KEY,
    program_id  uuid NOT NULL REFERENCES programs (id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    -- Order within the program; 1 is the first level a student is admitted at.
    sequence    smallint NOT NULL CHECK (sequence > 0),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (program_id, sequence)
);

CREATE INDEX program_levels_program_idx ON program_levels (program_id);

-- Where a student currently stands in their program's level sequence.
-- Nullable: a program without configured levels simply has no promotion
-- rules to apply, same as a student with no program at all.
ALTER TABLE students
    ADD COLUMN current_level_id uuid REFERENCES program_levels (id) ON DELETE RESTRICT;

CREATE INDEX students_current_level_idx ON students (current_level_id);

-- One row per level: what cumulative GPA a student at this level needs to
-- advance, and whether that advancement counts as a distinction, or falls
-- short into probation rather than an outright retake.
CREATE TABLE promotion_rules (
    program_level_id         uuid PRIMARY KEY REFERENCES program_levels (id) ON DELETE CASCADE,
    min_gpa_to_promote       double precision NOT NULL CHECK (min_gpa_to_promote BETWEEN 0 AND 4),
    -- At or above this CGPA, promotion is "with distinction" rather than a plain pass.
    min_gpa_for_distinction  double precision CHECK (min_gpa_for_distinction IS NULL OR min_gpa_for_distinction BETWEEN 0 AND 4),
    -- Below min_gpa_to_promote but at or above this: probation, not a retake.
    min_gpa_for_probation    double precision CHECK (min_gpa_for_probation IS NULL OR min_gpa_for_probation BETWEEN 0 AND 4),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    CHECK (min_gpa_for_distinction IS NULL OR min_gpa_for_distinction >= min_gpa_to_promote),
    CHECK (min_gpa_for_probation IS NULL OR min_gpa_for_probation <= min_gpa_to_promote)
);

-- The audit trail of every promotion decision made -- who was evaluated,
-- against what CGPA, and what happened. Never deleted when a level is
-- (program_levels' own FKs from here are RESTRICT), so history survives a
-- program's levels being restructured later.
CREATE TABLE promotion_records (
    id                  uuid PRIMARY KEY,
    student_user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    term_id             uuid NOT NULL REFERENCES terms (id),
    from_level_id       uuid NOT NULL REFERENCES program_levels (id) ON DELETE RESTRICT,
    -- NULL when the student didn't advance (probation or retained).
    to_level_id         uuid REFERENCES program_levels (id) ON DELETE RESTRICT,
    outcome             text NOT NULL CHECK (outcome IN ('promoted', 'promoted_with_distinction', 'probation', 'retained')),
    cgpa_at_evaluation  double precision NOT NULL,
    decided_by          uuid NOT NULL REFERENCES users (id),
    decided_at          timestamptz NOT NULL DEFAULT now(),
    -- A student is evaluated at most once per term; re-running a promotion
    -- pass for a term already decided is a safe no-op for that student.
    UNIQUE (student_user_id, term_id)
);

CREATE INDEX promotion_records_student_idx ON promotion_records (student_user_id);
CREATE INDEX promotion_records_term_idx ON promotion_records (term_id);
