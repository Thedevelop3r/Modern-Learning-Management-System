-- Tenant database: roles as permission bundles, organisation structure and
-- the audit log (PLAN.md §7.3, §7.4, §9.2).
--
-- Permission keys are defined in code (`mlms-rbac`); roles store them as data
-- so organisations can clone and create custom roles. `*` grants everything.

CREATE TABLE roles (
    key          text PRIMARY KEY CHECK (key ~ '^[a-z][a-z0-9_-]{1,62}$'),
    name         text NOT NULL,
    system       boolean NOT NULL DEFAULT false,
    permissions  text[] NOT NULL DEFAULT '{}',
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);

-- System roles (PLAN.md §7.4). Later migrations update them the same way.
INSERT INTO roles (key, name, system, permissions) VALUES
    ('owner', 'Organisation owner', true, '{*}'),
    ('admin', 'Admin', true, '{org.settings.manage,org.structure.view,org.structure.manage,role.view,role.manage,role.assign,user.view,user.manage,audit.view,academics.manage,enrollment.manage,report.view}'),
    ('principal', 'Principal / Dean', true, '{org.structure.view,role.view,user.view,audit.view,report.view}'),
    ('head_of_department', 'Head of department', true, '{org.structure.view,user.view,academics.manage,course.content.manage,report.view}'),
    ('admission_officer', 'Admission officer', true, '{org.structure.view,user.view,student.admit}'),
    ('registrar', 'Registrar / Examination officer', true, '{org.structure.view,user.view,academics.manage,enrollment.manage}'),
    ('teacher', 'Teacher', true, '{org.structure.view,course.content.manage,live_session.host,assessment.manage,grade.edit,attendance.mark}'),
    ('teaching_assistant', 'Teaching assistant', true, '{grade.edit,attendance.mark}'),
    ('finance_officer', 'Accounts / Finance officer', true, '{user.view,finance.manage}'),
    ('librarian', 'Librarian', true, '{}'),
    ('it_support', 'IT support', true, '{user.view,user.manage}'),
    ('counsellor', 'Counsellor', true, '{user.view,report.view}'),
    ('student', 'Student', true, '{}'),
    ('guardian', 'Guardian / Parent', true, '{}')
ON CONFLICT (key) DO UPDATE
    SET name = EXCLUDED.name, permissions = EXCLUDED.permissions, updated_at = now()
    WHERE roles.system;

ALTER TABLE role_assignments
    ADD CONSTRAINT role_assignments_role_fkey
    FOREIGN KEY (role) REFERENCES roles (key) ON UPDATE CASCADE;

CREATE TABLE campuses (
    id          uuid PRIMARY KEY,
    code        text NOT NULL CHECK (code ~ '^[A-Z0-9][A-Z0-9-]{0,15}$'),
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX campuses_code_key ON campuses (code);

-- Departments may belong to a campus or be organisation-wide (campus_id NULL).
CREATE TABLE departments (
    id          uuid PRIMARY KEY,
    campus_id   uuid REFERENCES campuses (id) ON DELETE RESTRICT,
    code        text NOT NULL CHECK (code ~ '^[A-Z0-9][A-Z0-9-]{0,15}$'),
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX departments_code_key ON departments (code);
CREATE INDEX departments_campus_idx ON departments (campus_id);

-- Append-only record of administrative actions.
CREATE TABLE audit_log (
    id             uuid PRIMARY KEY,
    occurred_at    timestamptz NOT NULL DEFAULT now(),
    actor_user_id  uuid REFERENCES users (id) ON DELETE SET NULL,
    action         text NOT NULL,
    target_type    text NOT NULL,
    target_id      text NOT NULL,
    details        jsonb NOT NULL DEFAULT '{}'
);

CREATE INDEX audit_log_occurred_idx ON audit_log (occurred_at DESC, id DESC);
