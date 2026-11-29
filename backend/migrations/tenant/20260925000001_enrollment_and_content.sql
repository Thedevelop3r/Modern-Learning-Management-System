-- Tenant database: enrolment, manual timetable, course content and manual
-- attendance (PLAN.md §9.4, §9.5, §9.9). All four attach to sections, the
-- same granularity role assignments and the gradebook use (see the comment
-- on `sections` in 20260918000001_academics.sql).

-- A student's membership in a section. History is kept (a drop doesn't
-- delete the row) so past terms stay on the record; a student may be
-- re-enrolled in the same section after a drop, hence the partial unique
-- index rather than a plain one.
CREATE TABLE enrollments (
    id                uuid PRIMARY KEY,
    section_id        uuid NOT NULL REFERENCES sections (id) ON DELETE RESTRICT,
    student_user_id   uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    status            text NOT NULL DEFAULT 'active'
                        CHECK (status IN ('active', 'dropped', 'completed')),
    enrolled_at       timestamptz NOT NULL DEFAULT now(),
    dropped_at        timestamptz,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX enrollments_active_key ON enrollments (student_user_id, section_id)
    WHERE status = 'active';
CREATE INDEX enrollments_section_idx ON enrollments (section_id) WHERE status = 'active';
CREATE INDEX enrollments_student_idx ON enrollments (student_user_id);

-- A weekly recurring meeting time for a section. Manual entry only (PLAN.md
-- §9.4's P0 scope); clash detection is a P1 timetable builder.
CREATE TABLE timetable_periods (
    id            uuid PRIMARY KEY,
    section_id    uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    -- 0 = Sunday .. 6 = Saturday (school-week convention; matches most of
    -- the launch markets, which run Sunday/Monday-start weeks).
    day_of_week   smallint NOT NULL CHECK (day_of_week BETWEEN 0 AND 6),
    starts_at     time NOT NULL,
    ends_at       time NOT NULL,
    location      text CHECK (length(location) <= 100),
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at > starts_at)
);

CREATE INDEX timetable_periods_section_idx ON timetable_periods (section_id);

-- Course content (PLAN.md §9.5): a module groups lessons; a lesson is rich
-- text, a link, or an uploaded file (object key in the tenant's bucket,
-- `sections/{section_id}/content/{lesson_id}/{file_name}` — see
-- mlms-storage). Scoped to the section (not the course), unlike PLAN.md
-- §11.1's illustrative `courses/{course_id}/content/` prefix, so a section's
-- own teacher can manage it without a department/course-wide grant — the
-- same scoping grades and attendance already use.
CREATE TABLE course_modules (
    id            uuid PRIMARY KEY,
    section_id    uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    title         text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    position      integer NOT NULL DEFAULT 0,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX course_modules_section_idx ON course_modules (section_id, position);

CREATE TABLE lessons (
    id             uuid PRIMARY KEY,
    module_id      uuid NOT NULL REFERENCES course_modules (id) ON DELETE CASCADE,
    title          text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    kind           text NOT NULL CHECK (kind IN ('text', 'link', 'file')),
    -- 'text': rich-text/markdown body. 'link': the URL. 'file': null (the
    -- object key and metadata below describe it instead).
    body           text,
    storage_key    text,
    file_name      text,
    file_size      bigint,
    content_type   text,
    position       integer NOT NULL DEFAULT 0,
    published      boolean NOT NULL DEFAULT true,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX lessons_module_idx ON lessons (module_id, position);

-- Manual attendance per class session (PLAN.md §9.9); one row per student
-- per section per day. Auto-capture from live classes is a later addition.
CREATE TABLE attendance_records (
    id                uuid PRIMARY KEY,
    section_id        uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    session_date      date NOT NULL,
    student_user_id   uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    status            text NOT NULL CHECK (status IN ('present', 'absent', 'late', 'excused')),
    note              text CHECK (length(note) <= 500),
    marked_by         uuid REFERENCES users (id) ON DELETE SET NULL,
    marked_at         timestamptz NOT NULL DEFAULT now(),
    UNIQUE (section_id, session_date, student_user_id)
);

CREATE INDEX attendance_records_section_date_idx ON attendance_records (section_id, session_date);
CREATE INDEX attendance_records_student_idx ON attendance_records (student_user_id);
