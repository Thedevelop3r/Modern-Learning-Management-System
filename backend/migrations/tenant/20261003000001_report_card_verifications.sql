-- Report cards and transcripts (PLAN.md §9.8's P1 bullet, the last piece):
-- every generated document carries a verification code (printed and as a QR
-- code) that a third party can check without needing the original file. The
-- plaintext code is handed to the caller once and never stored -- only its
-- SHA-256 hash, same pattern as `crates/auth`'s refresh tokens.

CREATE TABLE report_card_verifications (
    id              uuid PRIMARY KEY,
    token_hash      bytea NOT NULL UNIQUE,
    student_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- 'report_card' (one term) or 'transcript' (every published term).
    kind            text NOT NULL CHECK (kind IN ('report_card', 'transcript')),
    term_id         uuid REFERENCES terms (id),
    issued_by       uuid NOT NULL REFERENCES users (id),
    issued_at       timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'report_card') = (term_id IS NOT NULL))
);

CREATE INDEX report_card_verifications_student_idx ON report_card_verifications (student_user_id);
