-- Lesson completion tracking and prerequisites (PLAN.md §9.5's own P1
-- bullet's other two clauses, alongside the `available_from` drip-release
-- gate this same table already has): a student marks a lesson done, and a
-- lesson can require another lesson in the same section be completed
-- first before it shows up at all -- the same "just don't show it yet"
-- gating `available_from` already established, extended to a dependency
-- rather than only a date.
ALTER TABLE lessons
    ADD COLUMN prerequisite_lesson_id uuid REFERENCES lessons (id) ON DELETE SET NULL;

CREATE TABLE lesson_completions (
    lesson_id       uuid NOT NULL REFERENCES lessons (id) ON DELETE CASCADE,
    student_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    completed_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (lesson_id, student_user_id)
);

CREATE INDEX lesson_completions_student_idx ON lesson_completions (student_user_id);
