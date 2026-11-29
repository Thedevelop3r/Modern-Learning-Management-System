-- Stripe sync for the plan builder (PLAN.md §11.5's own "Stripe sync"):
-- storage for the Stripe object ids `mlms_billing::StripeClient` creates.
-- `NULL` everywhere Stripe sync is skipped (no `stripe_secret_key`
-- configured, or a plan created/edited before it was) -- the same
-- optional-until-configured shape `subscriptions.stripe_customer_id`
-- already established in the billing scaffold (Phase L).

ALTER TABLE plans ADD COLUMN stripe_product_id text;
ALTER TABLE plan_versions ADD COLUMN stripe_price_id text;
