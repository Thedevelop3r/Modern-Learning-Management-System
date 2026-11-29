ALTER TABLE plans DROP CONSTRAINT plans_code_check;

ALTER TABLE subscriptions
    ADD COLUMN pending_checkout_session_id text,
    ADD COLUMN pending_checkout_plan_code text REFERENCES plans(code),
    ADD COLUMN pending_checkout_price_id text;
