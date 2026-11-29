-- Exam scheduling and seating (PLAN.md §9.7's own P1 bullet's first two
-- clauses -- "scheduling, seating/rooms"; essay & file-upload questions,
-- moderation, accommodations and webcam proctoring are the rest of that
-- same bullet and are not attempted here). One exam sits on a section,
-- at a date/time/room; a seat number is assigned per actively-enrolled
-- student once the roster is known, the same way `checkin_sessions`
-- reuses `sections` rather than modelling its own class.
CREATE TABLE exams (
    id         uuid PRIMARY KEY,
    section_id uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    title      text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    exam_date  date NOT NULL,
    starts_at  time NOT NULL,
    ends_at    time NOT NULL,
    room       text CHECK (length(room) <= 100),
    created_by uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at > starts_at)
);

CREATE INDEX exams_section_idx ON exams (section_id, exam_date);

CREATE TABLE exam_seats (
    exam_id         uuid NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
    student_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    seat_number     text NOT NULL CHECK (length(seat_number) BETWEEN 1 AND 20),
    PRIMARY KEY (exam_id, student_user_id),
    UNIQUE (exam_id, seat_number)
);
