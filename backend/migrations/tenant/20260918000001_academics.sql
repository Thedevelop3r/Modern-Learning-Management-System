-- Tenant database: the academic calendar, courses, curricula, course
-- offerings per term and sections (PLAN.md §8, §9.2, §9.4).
--
-- Teachers of a section are role assignments scoped to it
-- (role_assignments.scope_type = 'section'), so there is no separate table.

CREATE TABLE academic_years (
    id          uuid PRIMARY KEY,
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 50),
    starts_on   date NOT NULL,
    ends_on     date NOT NULL,
    -- The year shown by default; at most one.
    is_current  boolean NOT NULL DEFAULT false,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_on > starts_on)
);

CREATE UNIQUE INDEX academic_years_name_key ON academic_years (name);
CREATE UNIQUE INDEX academic_years_current_key ON academic_years (is_current) WHERE is_current;

-- Terms, semesters or quarters inside a year. Services keep them inside the
-- year and apart from each other.
CREATE TABLE terms (
    id                uuid PRIMARY KEY,
    academic_year_id  uuid NOT NULL REFERENCES academic_years (id) ON DELETE CASCADE,
    name              text NOT NULL CHECK (length(name) BETWEEN 1 AND 50),
    starts_on         date NOT NULL,
    ends_on           date NOT NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_on > starts_on)
);

CREATE UNIQUE INDEX terms_year_name_key ON terms (academic_year_id, name);

-- A subject taught, independent of when: "CS101 Programming Fundamentals".
CREATE TABLE courses (
    id             uuid PRIMARY KEY,
    department_id  uuid REFERENCES departments (id) ON DELETE RESTRICT,
    code           text NOT NULL CHECK (code ~ '^[A-Z0-9][A-Z0-9-]{0,15}$'),
    title          text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX courses_code_key ON courses (code);
CREATE INDEX courses_department_idx ON courses (department_id);

-- Curriculum: the courses a program is made of, by stage (school grade
-- level, university year or semester number).
CREATE TABLE program_courses (
    program_id  uuid NOT NULL REFERENCES programs (id) ON DELETE CASCADE,
    course_id   uuid NOT NULL REFERENCES courses (id) ON DELETE CASCADE,
    stage       smallint CHECK (stage BETWEEN 1 AND 20),
    required    boolean NOT NULL DEFAULT true,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (program_id, course_id)
);

CREATE INDEX program_courses_course_idx ON program_courses (course_id);

-- A course running in a term.
CREATE TABLE course_offerings (
    id          uuid PRIMARY KEY,
    course_id   uuid NOT NULL REFERENCES courses (id) ON DELETE RESTRICT,
    term_id     uuid NOT NULL REFERENCES terms (id) ON DELETE RESTRICT,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX course_offerings_course_term_key ON course_offerings (course_id, term_id);
CREATE INDEX course_offerings_term_idx ON course_offerings (term_id);

-- A class group of an offering, e.g. "A" or "3A". Enrolments, timetables,
-- live sessions and gradebooks attach here.
CREATE TABLE sections (
    id           uuid PRIMARY KEY,
    offering_id  uuid NOT NULL REFERENCES course_offerings (id) ON DELETE RESTRICT,
    code         text NOT NULL CHECK (code ~ '^[A-Z0-9][A-Z0-9-]{0,15}$'),
    campus_id    uuid REFERENCES campuses (id) ON DELETE RESTRICT,
    capacity     integer CHECK (capacity BETWEEN 1 AND 10000),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX sections_offering_code_key ON sections (offering_id, code);
CREATE INDEX sections_campus_idx ON sections (campus_id);

-- Finds the people scoped to a program, course or section.
CREATE INDEX role_assignments_scope_idx ON role_assignments (scope_type, scope_id)
    WHERE scope_id IS NOT NULL;
