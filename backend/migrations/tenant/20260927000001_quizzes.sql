-- Tenant database: quizzes with auto-grading (PLAN.md §9.7's P0 scope: MCQ,
-- multi-select, true/false, short answer, numeric; a question bank;
-- randomisation of question order; time limits). Exams (scheduling,
-- seating, essay/file questions, moderation, webcam proctoring) are a
-- separate, later addition — see §9.7.1.
--
-- Attaches to the section, like the rest of coursework. A question lives in
-- a section's bank (`quiz_questions`) and a quiz picks a subset of it
-- (`quiz_items`); this keeps a question reusable across quizzes without
-- duplicating its content, at the cost that editing a bank question after
-- it's been used in a quiz changes it everywhere it's referenced — no
-- snapshotting yet (a known, documented gap, not a bug).

-- A reusable question. `options`/`correct_options` are for mcq, multi_select
-- and true_false; `correct_answers` for short_answer; `correct_number`/
-- `numeric_tolerance` for numeric. The columns unused by a question's kind
-- stay null; enforcing that precisely needs a check per kind, which the API
-- layer does instead of a giant CHECK constraint here.
CREATE TABLE quiz_questions (
    id                  uuid PRIMARY KEY,
    section_id          uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    kind                text NOT NULL
                          CHECK (kind IN ('mcq', 'multi_select', 'true_false', 'short_answer', 'numeric')),
    prompt              text NOT NULL CHECK (length(prompt) BETWEEN 1 AND 2000),
    -- [{"id": "a", "text": "Paris"}, ...]
    options             jsonb,
    -- ["a"] for mcq/true_false, ["a","c"] for multi_select: option ids.
    correct_options     jsonb,
    -- Acceptable text answers for short_answer, compared case-insensitively.
    correct_answers     jsonb,
    correct_number      numeric(12, 4),
    numeric_tolerance   numeric(12, 4) NOT NULL DEFAULT 0,
    default_points      numeric(6, 2) NOT NULL DEFAULT 1 CHECK (default_points > 0),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX quiz_questions_section_idx ON quiz_questions (section_id);

CREATE TABLE quizzes (
    id                  uuid PRIMARY KEY,
    section_id          uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    title               text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    instructions        text,
    due_at              timestamptz,
    time_limit_minutes  integer CHECK (time_limit_minutes > 0),
    -- Attempts allowed per student; null = unlimited.
    max_attempts        integer CHECK (max_attempts > 0),
    shuffle_questions   boolean NOT NULL DEFAULT false,
    allow_late          boolean NOT NULL DEFAULT true,
    published           boolean NOT NULL DEFAULT true,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX quizzes_section_idx ON quizzes (section_id);

-- The questions in a quiz, in order, with the points they're worth *in this
-- quiz* (a bank question's default_points is just the starting value when
-- added). RESTRICT: a question used in a quiz can't be deleted out from
-- under it.
CREATE TABLE quiz_items (
    quiz_id       uuid NOT NULL REFERENCES quizzes (id) ON DELETE CASCADE,
    question_id   uuid NOT NULL REFERENCES quiz_questions (id) ON DELETE RESTRICT,
    position      integer NOT NULL,
    points        numeric(6, 2) NOT NULL CHECK (points > 0),
    PRIMARY KEY (quiz_id, question_id)
);

CREATE INDEX quiz_items_question_idx ON quiz_items (question_id);

-- One student's attempt. `question_order` is the presented order (captured
-- once at start, for a stable reload mid-attempt and, when
-- `shuffle_questions` is on, a per-student shuffle) — a JSON array of
-- question id strings. Grading (score, max_score, submitted_at, late) is
-- filled in on submit; before that the attempt is in progress.
CREATE TABLE quiz_attempts (
    id                uuid PRIMARY KEY,
    quiz_id           uuid NOT NULL REFERENCES quizzes (id) ON DELETE CASCADE,
    student_user_id   uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    attempt_number    integer NOT NULL CHECK (attempt_number > 0),
    question_order    jsonb NOT NULL,
    started_at        timestamptz NOT NULL DEFAULT now(),
    submitted_at      timestamptz,
    late              boolean NOT NULL DEFAULT false,
    score             numeric(6, 2),
    max_score         numeric(6, 2)
);

CREATE UNIQUE INDEX quiz_attempts_key ON quiz_attempts (quiz_id, student_user_id, attempt_number);
CREATE INDEX quiz_attempts_student_idx ON quiz_attempts (student_user_id);

-- One answer to one question within an attempt. `correct`/`points_awarded`
-- are set at grading time (immediately on submit — every supported
-- question kind auto-grades, so there's no separate "pending review" state
-- yet).
CREATE TABLE quiz_answers (
    attempt_id         uuid NOT NULL REFERENCES quiz_attempts (id) ON DELETE CASCADE,
    question_id        uuid NOT NULL REFERENCES quiz_questions (id) ON DELETE RESTRICT,
    selected_options   jsonb,
    text_answer        text,
    number_answer      numeric(12, 4),
    correct            boolean,
    points_awarded     numeric(6, 2),
    PRIMARY KEY (attempt_id, question_id)
);
