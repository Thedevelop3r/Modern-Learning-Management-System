-- Organisation SMS (Twilio) and WhatsApp (Meta Cloud API) notification channel settings.
CREATE TABLE messaging_channel_settings (
    singleton                    BOOLEAN PRIMARY KEY DEFAULT true CHECK (singleton),
    sms_enabled                  BOOLEAN NOT NULL DEFAULT false,
    twilio_account_sid           TEXT,
    twilio_auth_token_sealed     TEXT,
    twilio_from_number           TEXT,
    whatsapp_enabled             BOOLEAN NOT NULL DEFAULT false,
    whatsapp_phone_number_id     TEXT,
    whatsapp_access_token_sealed TEXT,
    updated_at                   TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO messaging_channel_settings (singleton) VALUES (true) ON CONFLICT DO NOTHING;
