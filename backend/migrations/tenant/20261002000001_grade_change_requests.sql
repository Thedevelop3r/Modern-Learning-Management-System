-- Grade change requests with audit (PLAN.md §9.8's P1 bullet, the last
-- piece): the one sanctioned way to correct a single student's already-
-- published result. `course_results` rows are otherwise locked once
-- published (`calculation.rs`/`results_workflow.rs`) -- this is a
-- request-and-approve flow, not a direct edit, with the before/after
-- values snapshotted onto the request itself so the audit trail survives
-- even if the row is corrected again later.

CREATE TABLE grade_change_requests (
    id                     uuid PRIMARY KEY,
    course_result_id       uuid NOT NULL REFERENCES course_results (id) ON DELETE CASCADE,
    requested_by           uuid NOT NULL REFERENCES users (id),
    requested_at           timestamptz NOT NULL DEFAULT now(),
    reason                 text NOT NULL,
    requested_percent      numeric(5, 2) NOT NULL,
    state                  text NOT NULL DEFAULT 'pending'
                           CHECK (state IN ('pending', 'applied', 'rejected')),
    reviewed_by            uuid REFERENCES users (id),
    reviewed_at            timestamptz,
    review_note            text,
    -- Snapshotted from course_results at request time, so the request
    -- itself records exactly what changed even after the row moves on.
    previous_percent       numeric(5, 2) NOT NULL,
    previous_band_label    text,
    previous_grade_points  numeric(6, 3) NOT NULL
);

CREATE INDEX grade_change_requests_course_result_idx ON grade_change_requests (course_result_id);

-- At most one request awaiting review per result at a time.
CREATE UNIQUE INDEX grade_change_requests_one_pending_idx
    ON grade_change_requests (course_result_id) WHERE state = 'pending';
