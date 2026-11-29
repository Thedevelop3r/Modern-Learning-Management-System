-- A per-user secret token for the calendar feed (PLAN.md §9.10's own "with
-- iCal export" P1 clause): a calendar app can't send a bearer token on its
-- own periodic refetch, so the export URL itself carries the secret
-- instead, the same shape `report_card_verifications` already established
-- for a QR code's own public verification link -- only the SHA-256 hash is
-- stored, one row per user (regenerating overwrites it, which is how this
-- token is revoked).
CREATE TABLE calendar_feed_tokens (
    user_id     uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    token_hash  bytea NOT NULL UNIQUE,
    created_at  timestamptz NOT NULL DEFAULT now()
);
