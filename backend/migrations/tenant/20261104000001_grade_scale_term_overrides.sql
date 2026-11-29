-- Per-term grading-scale overrides (PLAN.md §9.8: "different scales per
-- program, department or term"). `grade_scale_assignments` was already a
-- polymorphic scope table for department/program; this just widens its
-- `scope_type` to also accept `term`, reusing the exact same table, index,
-- REST endpoints and Flutter model rather than adding a parallel one.

ALTER TABLE grade_scale_assignments DROP CONSTRAINT grade_scale_assignments_scope_type_check;
ALTER TABLE grade_scale_assignments ADD CONSTRAINT grade_scale_assignments_scope_type_check
    CHECK (scope_type IN ('department', 'program', 'term'));
