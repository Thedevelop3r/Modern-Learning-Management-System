-- The admission portal (docs/plans/0001-signup-admissions-mail.md §3.4, §5):
-- applicant accounts, the portal's own content and form, its public
-- announcements, and the emails sent as an application moves along.

-- People applying to this organisation. Not `users`: they aren't members,
-- hold no roles and can't reach anything but their own applications.
CREATE TABLE applicants (
    id                uuid PRIMARY KEY,
    email             text NOT NULL UNIQUE
                          CHECK (email = lower(email) AND length(email) BETWEEN 3 AND 254),
    display_name      text NOT NULL CHECK (length(display_name) BETWEEN 1 AND 200),
    password_hash     text NOT NULL,
    -- The address is a development fake inbox the platform made up at signup.
    uses_fake_email   boolean NOT NULL DEFAULT false,
    email_verified_at timestamptz,
    -- Every session token carries this; changing it (password reset, sign
    -- out everywhere) ends every existing session at once.
    token_epoch       uuid NOT NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    last_sign_in_at   timestamptz
);

-- One live code per applicant per purpose, stored only as a hash.
CREATE TABLE applicant_codes (
    applicant_id uuid NOT NULL REFERENCES applicants (id) ON DELETE CASCADE,
    purpose      text NOT NULL CHECK (purpose IN ('verify', 'reset')),
    code_hash    bytea NOT NULL,
    expires_at   timestamptz NOT NULL,
    attempts     integer NOT NULL DEFAULT 0,
    send_count   integer NOT NULL DEFAULT 1,
    sent_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (applicant_id, purpose)
);

ALTER TABLE applications
    ADD COLUMN applicant_id uuid REFERENCES applicants (id) ON DELETE SET NULL,
    ADD COLUMN withdrawn_at timestamptz;
ALTER TABLE applications DROP CONSTRAINT applications_status_check;
ALTER TABLE applications ADD CONSTRAINT applications_status_check
    CHECK (status IN ('submitted', 'under_review', 'accepted', 'rejected', 'withdrawn'));
CREATE INDEX applications_applicant_idx ON applications (applicant_id, submitted_at DESC);

-- The portal's own page: one row.
CREATE TABLE admission_portal (
    id              boolean PRIMARY KEY DEFAULT true CHECK (id),
    is_open         boolean NOT NULL DEFAULT false,
    -- Refuse the old anonymous `POST /v1/public/applications`, so every
    -- application comes from an applicant account.
    require_account boolean NOT NULL DEFAULT true,
    headline        text CHECK (length(headline) <= 200),
    intro           text CHECK (length(intro) <= 10000),
    requirements    text CHECK (length(requirements) <= 10000),
    contact_email   text CHECK (length(contact_email) <= 254),
    contact_phone   text CHECK (length(contact_phone) <= 32),
    opens_on        date,
    closes_on       date,
    updated_at      timestamptz NOT NULL DEFAULT now(),
    updated_by      uuid REFERENCES users (id) ON DELETE SET NULL,
    CHECK (opens_on IS NULL OR closes_on IS NULL OR closes_on >= opens_on)
);
INSERT INTO admission_portal DEFAULT VALUES;

-- Questions the application form asks on top of its fixed fields, for every
-- program or for one.
CREATE TABLE admission_form_fields (
    id          uuid PRIMARY KEY,
    label       text NOT NULL CHECK (length(label) BETWEEN 1 AND 200),
    help_text   text CHECK (length(help_text) <= 500),
    field_type  text NOT NULL
                    CHECK (field_type IN ('text', 'textarea', 'number', 'date', 'select', 'checkbox')),
    options     text[],
    required    boolean NOT NULL DEFAULT false,
    program_id  uuid REFERENCES programs (id) ON DELETE CASCADE,
    position    integer NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CHECK ((field_type = 'select') = (options IS NOT NULL))
);
CREATE INDEX admission_form_fields_order_idx ON admission_form_fields (position, created_at);

-- An application's answers. The question's label is copied in, so editing
-- or deleting a question later never changes what someone answered.
CREATE TABLE application_answers (
    id             uuid PRIMARY KEY,
    application_id uuid NOT NULL REFERENCES applications (id) ON DELETE CASCADE,
    field_id       uuid REFERENCES admission_form_fields (id) ON DELETE SET NULL,
    label          text NOT NULL,
    value          text NOT NULL CHECK (length(value) <= 5000),
    position       integer NOT NULL
);
CREATE INDEX application_answers_application_idx ON application_answers (application_id, position);

-- News on the public portal page; separate from members' announcements,
-- which are about scopes, read tracking and notifications.
CREATE TABLE portal_announcements (
    id         uuid PRIMARY KEY,
    title      text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    body       text NOT NULL CHECK (length(body) BETWEEN 1 AND 10000),
    created_by uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX portal_announcements_recent_idx ON portal_announcements (created_at DESC);

-- The organisation's own wording for automatic emails; a kind without a row
-- uses the built-in default (lms-api `admission_mail.rs`).
CREATE TABLE mail_templates (
    kind       text PRIMARY KEY CHECK (kind IN (
                   'application_received', 'application_under_review',
                   'entrance_test_scheduled', 'application_accepted',
                   'application_rejected', 'lms_welcome')),
    subject    text NOT NULL CHECK (length(subject) BETWEEN 1 AND 200),
    body       text NOT NULL CHECK (length(body) BETWEEN 1 AND 10000),
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by uuid REFERENCES users (id) ON DELETE SET NULL
);
