-- Student library book reservations (holds) and loan renewal tracking.
CREATE TABLE library_reservations (
    id              UUID PRIMARY KEY,
    item_id         UUID NOT NULL REFERENCES library_items (id) ON DELETE CASCADE,
    student_user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    status          TEXT NOT NULL DEFAULT 'active'
        CHECK (status IN ('active', 'fulfilled', 'cancelled')),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX library_reservations_active_uniq
    ON library_reservations (item_id, student_user_id)
    WHERE status = 'active';

CREATE INDEX library_reservations_student_idx
    ON library_reservations (student_user_id, created_at DESC);

ALTER TABLE library_loans
    ADD COLUMN IF NOT EXISTS renewals_count INTEGER NOT NULL DEFAULT 0 CHECK (renewals_count >= 0);
