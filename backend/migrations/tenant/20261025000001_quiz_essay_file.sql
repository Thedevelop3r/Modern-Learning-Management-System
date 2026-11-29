-- Essay & file-upload quiz questions (PLAN.md §9.7's own P1 bullet), the
-- two remaining question kinds after P0's five auto-graded ones. Both are
-- manually graded: `correct`/`points_awarded` stay NULL on submit --
-- "pending review", not "wrong" -- until a manager scores them via the
-- new grading endpoint.

ALTER TABLE quiz_questions DROP CONSTRAINT quiz_questions_kind_check;
ALTER TABLE quiz_questions ADD CONSTRAINT quiz_questions_kind_check
    CHECK (kind IN ('mcq', 'multi_select', 'true_false', 'short_answer', 'numeric', 'essay', 'file_upload'));

-- A file-upload answer's file, mirroring `assignment_submissions`'s own
-- shape.
ALTER TABLE quiz_answers
    ADD COLUMN storage_key text,
    ADD COLUMN file_name text,
    ADD COLUMN file_size bigint,
    ADD COLUMN content_type text;
