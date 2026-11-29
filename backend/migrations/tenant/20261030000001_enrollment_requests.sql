-- Enrolment add/drop requests (PLAN.md §9.4's own P0 bullet: "Enrolment
-- ..., add/drop with approvals"). A student requests to add or drop a
-- section; whoever holds `enrollment.manage` at that section approves or
-- rejects it -- the same resource-scoped, single-review-step shape
-- `leave_requests` already established, applied here to a different
-- domain. Approving actually performs the add/drop (see `enrollments.rs`);
-- this table only ever records the request and its outcome.
--
-- At most one pending request per student/section avoids duplicate spam
-- from resubmitting while a decision is still outstanding.
CREATE TABLE enrollment_requests (
    id                uuid PRIMARY KEY,
    kind              text NOT NULL CHECK (kind IN ('add', 'drop')),
    section_id        uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    student_user_id   uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    reason            text NOT NULL CHECK (length(reason) BETWEEN 1 AND 1000),
    state             text NOT NULL DEFAULT 'pending'
                        CHECK (state IN ('pending', 'approved', 'rejected')),
    reviewed_by       uuid REFERENCES users (id) ON DELETE SET NULL,
    reviewed_at       timestamptz,
    review_note       text CHECK (length(review_note) <= 1000),
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX enrollment_requests_student_idx ON enrollment_requests (student_user_id, created_at DESC);
CREATE INDEX enrollment_requests_pending_idx ON enrollment_requests (section_id) WHERE state = 'pending';
CREATE UNIQUE INDEX enrollment_requests_one_pending_key
    ON enrollment_requests (student_user_id, section_id) WHERE state = 'pending';
