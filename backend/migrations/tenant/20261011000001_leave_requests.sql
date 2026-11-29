-- Leave requests (PLAN.md §9.9's own P1 bullet, alongside QR-code check-in
-- and the already-shipped guardian absence notifications): any staff
-- member or student may request a leave, reviewed by whoever holds the
-- new `leave.manage` permission at their campus/department -- the same
-- resource-scoped review shape `grade_change_requests` already
-- established, applied here to a new domain rather than reusing an
-- existing permission that doesn't actually mean "approves leave".
--
-- `campus_id`/`department_id` are snapshotted from the requester's own
-- staff/student record at creation time (both tables already carry them),
-- not re-derived on every read -- the same snapshot-not-rejoin choice
-- `grade_change_requests` made for its own before/after values.
CREATE TABLE leave_requests (
    id                  uuid PRIMARY KEY,
    requester_user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    campus_id           uuid REFERENCES campuses (id) ON DELETE SET NULL,
    department_id       uuid REFERENCES departments (id) ON DELETE SET NULL,
    starts_on           date NOT NULL,
    ends_on             date NOT NULL,
    reason              text NOT NULL CHECK (length(reason) BETWEEN 1 AND 1000),
    state               text NOT NULL DEFAULT 'pending'
                          CHECK (state IN ('pending', 'approved', 'rejected')),
    reviewed_by         uuid REFERENCES users (id) ON DELETE SET NULL,
    reviewed_at         timestamptz,
    review_note         text CHECK (length(review_note) <= 1000),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_on >= starts_on)
);

CREATE INDEX leave_requests_requester_idx ON leave_requests (requester_user_id, created_at DESC);
CREATE INDEX leave_requests_pending_idx ON leave_requests (department_id, campus_id) WHERE state = 'pending';

-- Head of department reviews leave at department scope; admin gets it too,
-- for the same anti-escalation reason `results.review`/`results.publish`
-- were added to `admin` in 20261001000001_result_submissions.sql (assigning
-- a role needs every permission that role carries).
UPDATE roles SET permissions = permissions || '{leave.manage}', updated_at = now()
    WHERE key IN ('head_of_department', 'admin') AND system
    AND NOT ('leave.manage' = ANY(permissions));
