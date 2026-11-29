-- Result publication workflow: teacher -> head of department -> exam office
-- -> publish (PLAN.md §9.8's P1 bullet). One row per section, tracking the
-- current stage; the actual course_results write still happens through the
-- same publish logic the P0 direct-publish endpoint already uses, just
-- gated behind this approval chain instead of `grade.edit` alone.
--
-- Not covered here (separate PLAN §9.8 bullets, still out of scope): report
-- cards, transcripts (PDF, QR) and grade change requests after publication.

CREATE TABLE result_submissions (
    id            uuid PRIMARY KEY,
    section_id    uuid NOT NULL UNIQUE REFERENCES sections (id) ON DELETE CASCADE,
    state         text NOT NULL DEFAULT 'draft'
                  CHECK (state IN ('draft', 'submitted', 'hod_approved', 'published', 'returned')),
    submitted_by  uuid REFERENCES users (id),
    submitted_at  timestamptz,
    reviewed_by   uuid REFERENCES users (id),
    reviewed_at   timestamptz,
    review_note   text,
    published_by  uuid REFERENCES users (id),
    published_at  timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

-- New permission keys for the review and final-publish stages (`mlms-rbac`);
-- `grade.edit` already covers the teacher's submit step. Head of department
-- reviews at department scope; the registrar ("Examination officer" in the
-- seeded role name) does the final publish, typically organisation-wide.
-- `admin` gets both too: assigning a role needs every permission that role
-- carries (PLAN.md §7.3's anti-escalation rule), and `admin` already manages
-- academics, enrollment and role assignment broadly enough that it must be
-- able to hand out `head_of_department` and `registrar` themselves.
UPDATE roles SET permissions = permissions || '{results.review}', updated_at = now()
    WHERE key IN ('head_of_department', 'admin') AND system
    AND NOT ('results.review' = ANY(permissions));

UPDATE roles SET permissions = permissions || '{results.publish}', updated_at = now()
    WHERE key IN ('registrar', 'admin') AND system
    AND NOT ('results.publish' = ANY(permissions));
