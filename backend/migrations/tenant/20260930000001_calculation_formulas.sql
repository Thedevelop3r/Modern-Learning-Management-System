-- Tenant database: calculation formulas (PLAN.md §9.8's "Calculation
-- formulas" and "Versioning" bullets) — term GPA, CGPA with credit hours,
-- repeated-course policies, rounding rules and grace marks, layered on top
-- of P1's grade scales and weighted gradebook.
--
-- A formula is a small expression evaluated with `evalexpr` (no I/O, no
-- side effects — inherently sandboxed) against one course's own resolved
-- percent/band, turning it into a grade-point outcome for that course:
-- `percent` (0-100), `band_grade_points` (0 if no band matched),
-- `credit_hours` (that course's), `grace_marks` (the formula's own
-- configured constant, so the formula itself decides how, if at all, to use
-- it — e.g. `min(4.0, band_grade_points + grace_marks / 25.0)`). Term GPA
-- and CGPA are then a fixed credit-hour-weighted average of those
-- per-course outcomes — not themselves part of the configurable formula,
-- since that arithmetic is standard rather than institution-specific.
--
-- Versioning: `course_results` snapshots everything a transcript line needs
-- at publish time, so editing a grade scale or formula afterwards never
-- changes an already-published result. The full "teacher -> HOD -> exam
-- office -> publish" workflow, report cards and transcripts are P1 — this
-- slice only adds the minimal "publish a section's results" action P0's
-- versioning promise needs something to lock.

ALTER TABLE courses ADD COLUMN credit_hours numeric(4, 2) NOT NULL DEFAULT 1.0 CHECK (credit_hours > 0);

CREATE TABLE calculation_formulas (
    id                      uuid PRIMARY KEY,
    name                    text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    is_default              boolean NOT NULL DEFAULT false,
    -- evalexpr expression; bound variables: percent, band_grade_points,
    -- credit_hours, grace_marks. Must evaluate to a number.
    formula                 text NOT NULL CHECK (length(formula) BETWEEN 1 AND 2000),
    grace_marks             numeric(5, 2) NOT NULL DEFAULT 0,
    repeated_course_policy  text NOT NULL DEFAULT 'best'
                              CHECK (repeated_course_policy IN ('best', 'latest', 'average')),
    rounding_mode           text NOT NULL DEFAULT 'nearest'
                              CHECK (rounding_mode IN ('nearest', 'up', 'down', 'none')),
    decimal_places          integer NOT NULL DEFAULT 2 CHECK (decimal_places BETWEEN 0 AND 4),
    created_at              timestamptz NOT NULL DEFAULT now(),
    updated_at              timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX calculation_formulas_name_key ON calculation_formulas (name);

-- At most one default formula (used when nothing more specific applies).
CREATE UNIQUE INDEX calculation_formulas_one_default ON calculation_formulas ((true)) WHERE is_default;

-- Which formula a department or program uses instead of the default — same
-- shape as grade_scale_assignments (grade_scales.sql).
CREATE TABLE calculation_formula_assignments (
    scope_type              text NOT NULL CHECK (scope_type IN ('department', 'program')),
    scope_id                uuid NOT NULL,
    calculation_formula_id  uuid NOT NULL REFERENCES calculation_formulas (id) ON DELETE RESTRICT,
    PRIMARY KEY (scope_type, scope_id)
);

CREATE INDEX calculation_formula_assignments_formula_idx ON calculation_formula_assignments (calculation_formula_id);

-- A student's locked-in result for one section, once published. Everything
-- a transcript line needs is snapshotted here (percent, the band that
-- applied, the formula's grade-point outcome, credit hours); the
-- calculation_formula_id link is informational only (ON DELETE SET NULL) —
-- deleting or editing the formula afterwards never changes an
-- already-published row, since the row's own grade_points already has the
-- outcome baked in.
CREATE TABLE course_results (
    id                      uuid PRIMARY KEY,
    student_user_id         uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    section_id              uuid NOT NULL REFERENCES sections (id) ON DELETE RESTRICT,
    course_id               uuid NOT NULL REFERENCES courses (id) ON DELETE RESTRICT,
    term_id                 uuid NOT NULL REFERENCES terms (id) ON DELETE RESTRICT,
    credit_hours            numeric(4, 2) NOT NULL,
    percent                 numeric(5, 2) NOT NULL,
    band_label              text,
    band_grade_points       numeric(4, 2),
    grade_points            numeric(6, 3) NOT NULL,
    calculation_formula_id  uuid REFERENCES calculation_formulas (id) ON DELETE SET NULL,
    published_at            timestamptz NOT NULL DEFAULT now(),
    published_by            uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    -- Republishing a section (e.g. after fixing a grade) upserts, it
    -- doesn't duplicate.
    UNIQUE (student_user_id, section_id)
);

CREATE INDEX course_results_student_term_idx ON course_results (student_user_id, term_id);
CREATE INDEX course_results_student_course_idx ON course_results (student_user_id, course_id);
