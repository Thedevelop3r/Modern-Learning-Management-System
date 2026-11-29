-- Tenant database: configurable grading (PLAN.md §9.8). Institutions define
-- their own grade scales (bands with a label, percentage range and grade
-- points) instead of a fixed percentage system, and group a section's
-- assignments/quizzes into weighted categories for a weighted gradebook.
-- Calculation formulas (PLAN.md §9.8's sandboxed expression language),
-- drop-lowest across categories rather than within one, and scale
-- versioning at publication are a later addition — this slice is bands +
-- category weights only, layered on top of O2/O6's plain gradebook.

CREATE TABLE grade_scales (
    id          uuid PRIMARY KEY,
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    is_default  boolean NOT NULL DEFAULT false,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX grade_scales_name_key ON grade_scales (name);

-- At most one default scale (used when nothing more specific applies).
CREATE UNIQUE INDEX grade_scales_one_default ON grade_scales ((true)) WHERE is_default;

-- A band covers the closed range [min_percent, max_percent] of the final
-- percentage. Bands for a scale are expected not to overlap; the API
-- validates that on save rather than a constraint here (same choice as
-- quizzes.rs's per-kind columns — a precise CHECK would need to see every
-- other row).
CREATE TABLE grade_bands (
    id              uuid PRIMARY KEY,
    grade_scale_id  uuid NOT NULL REFERENCES grade_scales (id) ON DELETE CASCADE,
    min_percent     numeric(5, 2) NOT NULL CHECK (min_percent >= 0),
    max_percent     numeric(5, 2) NOT NULL CHECK (max_percent <= 100),
    label           text NOT NULL CHECK (length(label) BETWEEN 1 AND 20),
    grade_points    numeric(4, 2),
    is_passing      boolean NOT NULL DEFAULT true,
    color           text,
    sort_order      integer NOT NULL DEFAULT 0,
    CHECK (min_percent <= max_percent)
);

CREATE INDEX grade_bands_scale_idx ON grade_bands (grade_scale_id);

-- Which scale a department or program uses instead of the default (PLAN.md
-- §9.8's "scales per level"). Polymorphic scope, same shape as
-- role_assignments (structure_and_rbac.sql) — no FK per scope type, the API
-- checks the referenced department/program exists.
CREATE TABLE grade_scale_assignments (
    scope_type      text NOT NULL CHECK (scope_type IN ('department', 'program')),
    scope_id        uuid NOT NULL,
    grade_scale_id  uuid NOT NULL REFERENCES grade_scales (id) ON DELETE RESTRICT,
    PRIMARY KEY (scope_type, scope_id)
);

CREATE INDEX grade_scale_assignments_scale_idx ON grade_scale_assignments (grade_scale_id);

-- A section's weighted gradebook categories. Weights need not sum to 100 —
-- the weighted gradebook normalises across the categories that actually
-- have published items for a given student, so an empty category never
-- zeroes out a student's grade. `drop_lowest` drops that many of the
-- lowest-scoring items in the category (by percent) before averaging it.
CREATE TABLE assessment_categories (
    id              uuid PRIMARY KEY,
    section_id      uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    name            text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    weight_percent  numeric(5, 2) NOT NULL CHECK (weight_percent > 0),
    drop_lowest     integer NOT NULL DEFAULT 0 CHECK (drop_lowest >= 0),
    sort_order      integer NOT NULL DEFAULT 0,
    UNIQUE (section_id, name)
);

-- Assignments and quizzes are optionally tagged with one of their section's
-- categories; untagged items sit in an implicit "Uncategorized" bucket that
-- the weighted gradebook reports but never assigns a weight to.
ALTER TABLE assignments ADD COLUMN category_id uuid REFERENCES assessment_categories (id) ON DELETE SET NULL;
ALTER TABLE quizzes ADD COLUMN category_id uuid REFERENCES assessment_categories (id) ON DELETE SET NULL;
