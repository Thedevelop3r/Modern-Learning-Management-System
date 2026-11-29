-- Online admissions pipeline (PLAN.md §9.3's own P1 bullet's first three
-- clauses: "Online application forms (public link per program), document
-- upload, application review pipeline" -- entrance test scheduling, merit
-- lists and offer letters are the rest of that same bullet and are not
-- attempted here). A public applicant submits directly against a program,
-- with no account or session of their own -- there's no login for someone
-- who doesn't have one yet -- so an application's own id doubles as its
-- access token for attaching documents to it: an unguessable v4 UUID, the
-- same trust level as a share link, not a hashed secret like
-- `calendar_feed_tokens`'s own token, since nothing here is as sensitive
-- as a whole calendar feed.
CREATE TABLE applications (
    id              uuid PRIMARY KEY,
    program_id      uuid NOT NULL REFERENCES programs (id) ON DELETE CASCADE,
    first_name      text NOT NULL CHECK (length(first_name) BETWEEN 1 AND 100),
    last_name       text NOT NULL CHECK (length(last_name) BETWEEN 1 AND 100),
    date_of_birth   date,
    email           text NOT NULL CHECK (length(email) BETWEEN 3 AND 255),
    phone           text,
    guardian_name   text,
    guardian_email  text,
    guardian_phone  text,
    status          text NOT NULL DEFAULT 'submitted'
                        CHECK (status IN ('submitted', 'under_review', 'accepted', 'rejected')),
    review_notes    text CHECK (length(review_notes) <= 2000),
    decided_by      uuid REFERENCES users (id) ON DELETE SET NULL,
    decided_at      timestamptz,
    -- Set once `accept` creates the real student account.
    student_user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    submitted_at    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX applications_program_idx ON applications (program_id, submitted_at);
CREATE INDEX applications_status_idx ON applications (status, submitted_at);

CREATE TABLE application_documents (
    id              uuid PRIMARY KEY,
    application_id  uuid NOT NULL REFERENCES applications (id) ON DELETE CASCADE,
    storage_key     text NOT NULL,
    file_name       text NOT NULL,
    file_size       bigint NOT NULL,
    content_type    text NOT NULL,
    uploaded_at     timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX application_documents_application_idx ON application_documents (application_id);

UPDATE roles SET permissions = permissions || '{admissions.review}', updated_at = now()
    WHERE key IN ('admission_officer', 'admin') AND system
    AND NOT ('admissions.review' = ANY(permissions));
