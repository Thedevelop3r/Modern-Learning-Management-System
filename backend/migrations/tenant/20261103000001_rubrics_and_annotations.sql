-- Rubric-structured grading and annotated feedback on assignments
-- (PLAN.md §9.7's own P0 clause: "rubric grading, feedback with
-- annotations", the two items `20260926000001_assignments.sql`'s own
-- comment named as "a later addition; this is plain point scoring").
--
-- An assignment's rubric is optional and 1:1 with it. Once any submission
-- has actually been scored against it, the rubric is locked (the API
-- refuses further PUTs/DELETEs) -- editing criteria out from under an
-- already-graded submission would silently orphan its scores, so this is
-- simpler than versioning the rubric.
CREATE TABLE assignment_rubrics (
    id             uuid PRIMARY KEY,
    assignment_id  uuid NOT NULL UNIQUE REFERENCES assignments (id) ON DELETE CASCADE,
    title          text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE rubric_criteria (
    id           uuid PRIMARY KEY,
    rubric_id    uuid NOT NULL REFERENCES assignment_rubrics (id) ON DELETE CASCADE,
    title        text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    description  text,
    max_points   numeric(6, 2) NOT NULL CHECK (max_points > 0),
    position     smallint NOT NULL
);

CREATE UNIQUE INDEX rubric_criteria_position_idx ON rubric_criteria (rubric_id, position);

-- One score per criterion per submission. A submission's own overall
-- `assignment_submissions.score` is kept as the sum of these whenever its
-- assignment has a rubric -- the same relationship
-- `quiz_attempts.score`/`quiz_answers.points_awarded` already established
-- for essay/file-upload quiz questions.
CREATE TABLE submission_criterion_scores (
    submission_id  uuid NOT NULL REFERENCES assignment_submissions (id) ON DELETE CASCADE,
    criterion_id   uuid NOT NULL REFERENCES rubric_criteria (id) ON DELETE CASCADE,
    points         numeric(6, 2) NOT NULL CHECK (points >= 0),
    comment        text,
    PRIMARY KEY (submission_id, criterion_id)
);

-- Anchored feedback comments on a submission -- a margin note on a
-- particular line of a text response or page of an uploaded file --
-- distinct from `assignment_submissions.feedback`'s single overall summary
-- comment. `anchor` is a free-form location string (a line number, a page
-- number, a text offset range) the client interprets; the server never
-- parses it.
CREATE TABLE submission_annotations (
    id              uuid PRIMARY KEY,
    submission_id   uuid NOT NULL REFERENCES assignment_submissions (id) ON DELETE CASCADE,
    author_user_id  uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    anchor          text NOT NULL CHECK (length(anchor) BETWEEN 1 AND 100),
    body            text NOT NULL CHECK (length(body) BETWEEN 1 AND 2000),
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX submission_annotations_submission_idx ON submission_annotations (submission_id);
