-- Library overdue fine settings and ISBN lookup index.
CREATE TABLE library_fine_settings (
    singleton              BOOLEAN PRIMARY KEY DEFAULT true CHECK (singleton),
    daily_fine_cents       INTEGER NOT NULL DEFAULT 100 CHECK (daily_fine_cents BETWEEN 0 AND 1000000),
    grace_days             INTEGER NOT NULL DEFAULT 0 CHECK (grace_days BETWEEN 0 AND 60),
    auto_invoice_on_return BOOLEAN NOT NULL DEFAULT true,
    updated_at             TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO library_fine_settings (singleton) VALUES (true) ON CONFLICT DO NOTHING;

CREATE INDEX IF NOT EXISTS library_items_isbn_idx
    ON library_items (isbn)
    WHERE isbn IS NOT NULL;
