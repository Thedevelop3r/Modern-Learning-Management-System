-- Document templates: certificates (PLAN.md §9.2's own last clause).
-- A reusable template (title + body, with {name}/{date}/{organization}
-- placeholders an admin fills in by hand) and each certificate actually
-- issued from one, its rendered text frozen at issue time so a later
-- template edit never changes a certificate already handed out.
--
-- Verification is its own table, one row per *download* rather than per
-- issuance -- mirroring `report_card_verifications`' own precedent
-- (`report_cards.rs`): a certificate can be downloaded, and its QR code's
-- token printed, more than once, each with its own token.

CREATE TABLE certificate_templates (
    id uuid PRIMARY KEY,
    title text NOT NULL,
    body text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE certificate_issuances (
    id uuid PRIMARY KEY,
    template_id uuid REFERENCES certificate_templates(id) ON DELETE SET NULL,
    student_user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    rendered_title text NOT NULL,
    rendered_body text NOT NULL,
    issued_at timestamptz NOT NULL DEFAULT now(),
    issued_by uuid REFERENCES users(id) ON DELETE SET NULL
);

CREATE INDEX certificate_issuances_student_idx ON certificate_issuances (student_user_id);

CREATE TABLE certificate_verifications (
    id uuid PRIMARY KEY,
    token_hash bytea NOT NULL,
    issuance_id uuid NOT NULL REFERENCES certificate_issuances(id) ON DELETE CASCADE,
    issued_at timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX certificate_verifications_token_hash_idx ON certificate_verifications (token_hash);
