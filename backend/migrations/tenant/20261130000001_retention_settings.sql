-- Per-organisation data retention settings (0 = keep indefinitely).
CREATE TABLE retention_settings (
    singleton          BOOLEAN PRIMARY KEY DEFAULT true CHECK (singleton),
    recordings_days    INTEGER NOT NULL DEFAULT 90 CHECK (recordings_days >= 0),
    chat_messages_days INTEGER NOT NULL DEFAULT 365 CHECK (chat_messages_days >= 0),
    audit_log_days     INTEGER NOT NULL DEFAULT 730 CHECK (audit_log_days >= 0),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO retention_settings (singleton) VALUES (true);
