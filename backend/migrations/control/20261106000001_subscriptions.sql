-- Billing scaffold (PLAN.md §11.4-§11.5, §9.1's own "paid plans" clause):
-- one subscription row per organisation, recording which plan it's on and
-- whether a self-service change to a paid plan is still waiting on payment.
-- `stripe_customer_id`/`stripe_subscription_id` are placeholders for a real
-- Stripe integration (PLAN.md §11.5's own "Stripe sync") that this scaffold
-- doesn't perform -- nothing in this migration or the code that reads it
-- calls Stripe.

CREATE TABLE subscriptions (
    id                      uuid PRIMARY KEY,
    organization_id         uuid NOT NULL UNIQUE REFERENCES organizations(id),
    plan_code               text NOT NULL REFERENCES plans(code),
    -- 'pending_payment': a self-service upgrade was requested but payment
    -- hasn't been confirmed, so `organizations.plan` hasn't changed yet.
    status                  text NOT NULL DEFAULT 'active'
                            CHECK (status IN ('active', 'pending_payment', 'past_due', 'canceled')),
    billing_period          text NOT NULL DEFAULT 'monthly'
                            CHECK (billing_period IN ('monthly', 'annual')),
    current_period_start    timestamptz NOT NULL DEFAULT now(),
    current_period_end      timestamptz,
    trial_ends_at           timestamptz,
    stripe_customer_id      text,
    stripe_subscription_id  text,
    created_at              timestamptz NOT NULL DEFAULT now(),
    updated_at              timestamptz NOT NULL DEFAULT now()
);

-- Every existing organisation is already on the plan its own `plan` column
-- names (Free, by default) -- give each one a matching subscription row so
-- `GET /v1/billing` has something to read for organisations created before
-- this migration.
INSERT INTO subscriptions (id, organization_id, plan_code, status)
SELECT gen_random_uuid(), id, plan, 'active' FROM organizations;
