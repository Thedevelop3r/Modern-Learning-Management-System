-- Staff attendance (PLAN.md §9.9's own last unbuilt P1 bullet, closing it
-- entirely now that QR-code check-in, leave requests and guardian absence
-- alerts are all shipped): a daily present/absent/late/excused mark per
-- staff member, the same shape `attendance_records` already established
-- for students. Reviewed by whoever already holds `leave.manage` at that
-- staff member's own campus/department -- the same head-of-department/admin
-- audience leave requests already put there, reused rather than a new
-- permission invented for the same "who administers HR-ish things about
-- staff in my department" question.
CREATE TABLE staff_attendance_records (
    id            uuid PRIMARY KEY,
    staff_user_id uuid NOT NULL REFERENCES staff (user_id) ON DELETE CASCADE,
    session_date  date NOT NULL,
    status        text NOT NULL CHECK (status IN ('present', 'absent', 'late', 'excused')),
    note          text,
    marked_by     uuid REFERENCES users (id) ON DELETE SET NULL,
    marked_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (staff_user_id, session_date)
);

CREATE INDEX staff_attendance_records_staff_idx ON staff_attendance_records (staff_user_id, session_date);
