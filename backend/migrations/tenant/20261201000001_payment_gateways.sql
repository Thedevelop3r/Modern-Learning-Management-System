-- Pluggable online fee payment gateways (Stripe, PayFast, JazzCash, EasyPaisa)
-- and manual bank-transfer receipt submissions with admin approval.
CREATE TABLE payment_gateway_settings (
    provider              TEXT PRIMARY KEY
        CHECK (provider IN ('stripe', 'payfast', 'jazzcash', 'easypaisa', 'bank_transfer')),
    enabled               BOOLEAN NOT NULL DEFAULT false,
    public_key            TEXT,
    secret_key_sealed     BYTEA,
    webhook_secret_sealed BYTEA,
    currency              TEXT NOT NULL DEFAULT 'USD' CHECK (length(currency) BETWEEN 3 AND 10),
    bank_instructions     TEXT,
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE payment_submissions (
    id           UUID PRIMARY KEY,
    invoice_id   UUID NOT NULL REFERENCES invoices (id) ON DELETE CASCADE,
    submitted_by UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    provider     TEXT NOT NULL
        CHECK (provider IN ('stripe', 'payfast', 'jazzcash', 'easypaisa', 'bank_transfer')),
    reference    TEXT NOT NULL CHECK (length(reference) BETWEEN 1 AND 200),
    receipt_url  TEXT,
    note         TEXT CHECK (note IS NULL OR length(note) <= 500),
    status       TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'approved', 'rejected')),
    reviewed_by  UUID REFERENCES users (id) ON DELETE SET NULL,
    reviewed_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX payment_submissions_status_idx ON payment_submissions (status, created_at DESC);
CREATE INDEX payment_submissions_invoice_idx ON payment_submissions (invoice_id);
