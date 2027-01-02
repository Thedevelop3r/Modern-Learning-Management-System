-- Align payment_gateway_settings sealed secret columns with SecretBox's hex TEXT encoding.
ALTER TABLE payment_gateway_settings
    ALTER COLUMN secret_key_sealed TYPE TEXT USING convert_from(secret_key_sealed, 'UTF8'),
    ALTER COLUMN webhook_secret_sealed TYPE TEXT USING convert_from(webhook_secret_sealed, 'UTF8');
