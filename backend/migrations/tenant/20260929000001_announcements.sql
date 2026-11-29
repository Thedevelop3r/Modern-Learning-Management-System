-- Tenant database: announcements (PLAN.md §9.10's P0 scope). Posted at the
-- organisation, a department, or a section, with per-user read tracking for
-- an in-app unread badge. Direct/group chat, push notifications, moderation
-- and the calendar are P1 and not part of this slice.
--
-- Polymorphic scope, same shape as grade_scale_assignments
-- (grade_scales.sql) and role_assignments (structure_and_rbac.sql) — no FK
-- per scope type, the API checks the referenced department/section exists.
CREATE TABLE announcements (
    id          uuid PRIMARY KEY,
    scope_type  text NOT NULL CHECK (scope_type IN ('organization', 'department', 'section')),
    scope_id    uuid,
    title       text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    body        text NOT NULL CHECK (length(body) BETWEEN 1 AND 10000),
    created_by  uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK ((scope_type = 'organization') = (scope_id IS NULL))
);

CREATE INDEX announcements_scope_idx ON announcements (scope_type, scope_id);
CREATE INDEX announcements_created_idx ON announcements (created_at DESC);

-- Whether the signed-in user has already seen an announcement, for an
-- unread-count badge. A missing row means unread.
CREATE TABLE announcement_reads (
    announcement_id  uuid NOT NULL REFERENCES announcements (id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    read_at          timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (announcement_id, user_id)
);

-- Lets a department head, a section's teacher, or an org-wide role post
-- announcements at their own level — the existing scope-covering rules
-- (mlms-rbac) mean an organization-wide grant already covers every
-- department and section, so nothing else needs to change for that.
INSERT INTO roles (key, name, system, permissions) VALUES
    ('owner', 'Organisation owner', true, '{*}'),
    ('admin', 'Admin', true, '{org.settings.manage,org.structure.view,org.structure.manage,role.view,role.manage,role.assign,user.view,user.manage,audit.view,academics.manage,enrollment.manage,report.view,announcement.manage}'),
    ('principal', 'Principal / Dean', true, '{org.structure.view,role.view,user.view,audit.view,report.view,announcement.manage}'),
    ('head_of_department', 'Head of department', true, '{org.structure.view,user.view,academics.manage,course.content.manage,report.view,announcement.manage}'),
    ('teacher', 'Teacher', true, '{org.structure.view,course.content.manage,live_session.host,assessment.manage,grade.edit,attendance.mark,announcement.manage}')
ON CONFLICT (key) DO UPDATE
    SET name = EXCLUDED.name, permissions = EXCLUDED.permissions, updated_at = now()
    WHERE roles.system;
