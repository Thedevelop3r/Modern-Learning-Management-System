-- Tenant database: users and scoped role assignments (PLAN.md §7).
-- Applied to every tenant database; contains no reference to other tenants.

CREATE TABLE users (
    id             uuid PRIMARY KEY,
    email          text NOT NULL,
    display_name   text NOT NULL,
    password_hash  text NOT NULL,
    status         text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended')),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX users_email_key ON users (lower(email));

-- (user, role, scope). scope_id is NULL for organisation-wide assignments.
CREATE TABLE role_assignments (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role        text NOT NULL,
    scope_type  text NOT NULL CHECK (scope_type IN ('organization', 'campus', 'department', 'program', 'course', 'section')),
    scope_id    uuid,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX role_assignments_unique
    ON role_assignments (user_id, role, scope_type, COALESCE(scope_id, '00000000-0000-0000-0000-000000000000'));
