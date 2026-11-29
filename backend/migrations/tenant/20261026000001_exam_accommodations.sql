-- Exam accommodations & moderation (PLAN.md §9.7's own P1 bullet's
-- remaining clause after P46's scheduling/seating half: "moderation,
-- accommodations (extra time, breaks)"). Proctoring itself (§9.7.1,
-- gated on `exam.proctoring.review`) is a separate, much larger,
-- deliberately-out-of-scope sub-system -- this is plain per-student
-- extra time/break minutes plus an append-only invigilator note log.

-- At most one row per student per exam; extra_minutes/break_minutes
-- are informational (there's no live exam-taking timer to extend --
-- exams here only schedule a room/time slot), surfaced to the student
-- as their own adjusted end time.
CREATE TABLE exam_accommodations (
    exam_id         uuid NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
    student_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    extra_minutes   int NOT NULL DEFAULT 0 CHECK (extra_minutes BETWEEN 0 AND 480),
    break_minutes   int NOT NULL DEFAULT 0 CHECK (break_minutes BETWEEN 0 AND 480),
    notes           text CHECK (length(notes) <= 2000),
    created_by      uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (exam_id, student_user_id)
);

-- An invigilator's note or incident flag, optionally tied to one
-- student (a whole-room note, e.g. "fire drill, exam paused 10 min",
-- leaves `student_user_id` null). Append-only, like `audit_log` --
-- nothing here is ever edited or deleted.
CREATE TABLE exam_moderation_notes (
    id              uuid PRIMARY KEY,
    exam_id         uuid NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
    student_user_id uuid REFERENCES users (id) ON DELETE CASCADE,
    flagged         boolean NOT NULL DEFAULT false,
    note            text NOT NULL CHECK (length(note) BETWEEN 1 AND 2000),
    created_by      uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX exam_moderation_notes_exam_idx ON exam_moderation_notes (exam_id, created_at);
