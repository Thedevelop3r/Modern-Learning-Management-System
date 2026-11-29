-- QR-code check-in (PLAN.md §9.9's own remaining P1 clause, alongside the
-- already-shipped leave requests): a short-lived, single-section token a
-- teacher displays as a QR code (or reads aloud/writes on the board --
-- the same code either way), and any actively-enrolled student marks
-- themselves present with. Only the SHA-256 hash is stored -- the same
-- shape `report_card_verifications`/`calendar_feed_tokens` already
-- established for a secret shown once and checked by its hash from then
-- on.
CREATE TABLE checkin_sessions (
    id           uuid PRIMARY KEY,
    section_id   uuid NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    session_date date NOT NULL,
    token_hash   bytea NOT NULL UNIQUE,
    created_by   uuid REFERENCES users (id) ON DELETE SET NULL,
    expires_at   timestamptz NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX checkin_sessions_section_idx ON checkin_sessions (section_id, session_date);
