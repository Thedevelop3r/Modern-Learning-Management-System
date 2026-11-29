-- Plan catalogue for the marketing pricing page (PLAN.md §9.1, §11.4-§11.5).
-- Quotas beyond Free are starting points; a later plan builder lets platform
-- staff edit them without a deploy. NULL in a quota column means unlimited;
-- NULL in monthly_price_cents means "contact us" (Enterprise). Free is 0,
-- not NULL, so the pricing page can tell "free" and "contact us" apart.

CREATE TABLE plans (
    id                          uuid PRIMARY KEY,
    code                        text NOT NULL UNIQUE
                                CHECK (code IN ('free', 'plus', 'premium', 'enterprise')),
    name                        text NOT NULL,
    description                 text NOT NULL DEFAULT '',
    is_public                   boolean NOT NULL DEFAULT true,
    sort_order                  integer NOT NULL DEFAULT 0,
    highlight                   boolean NOT NULL DEFAULT false,
    trial_days                  integer NOT NULL DEFAULT 0,
    currency                    text NOT NULL DEFAULT 'USD',
    monthly_price_cents         integer,
    max_students                integer,
    max_staff                   integer,
    storage_gb                  integer,
    live_participants           integer,
    live_minutes_per_month      integer,
    -- NULL: recordings are kept until deleted (Free and Premium, PLAN.md D17).
    recordings_retention_days   integer,
    max_custom_domains          integer,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX plans_public_sort_idx ON plans (sort_order) WHERE is_public;

INSERT INTO plans (
    id, code, name, description, sort_order, highlight, trial_days, monthly_price_cents,
    max_students, max_staff, storage_gb, live_participants, live_minutes_per_month,
    recordings_retention_days, max_custom_domains
) VALUES
    (gen_random_uuid(), 'free', 'Free',
     'For small schools, individual tutors and evaluation.',
     0, false, 0, 0,
     50, 10, 5, 50, 3000, NULL, 0),
    (gen_random_uuid(), 'plus', 'Plus',
     'For growing schools that need more room and live-class capacity.',
     1, true, 14, 4900,
     500, 100, 50, 200, 20000, 365, 1),
    (gen_random_uuid(), 'premium', 'Premium',
     'For colleges and universities running at scale.',
     2, false, 14, 19900,
     5000, 1000, 500, 1000, 100000, NULL, 5),
    (gen_random_uuid(), 'enterprise', 'Enterprise',
     'Custom pricing and limits for large institutions and multi-campus groups.',
     3, false, 0, NULL,
     NULL, NULL, NULL, NULL, NULL, NULL, NULL);
