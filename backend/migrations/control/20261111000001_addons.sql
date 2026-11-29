-- Plan builder add-ons (PLAN.md §11.5's own "purchasable extras layered on
-- any plan: extra seats, extra storage, extra live minutes, white-label
-- app"). An add-on either bumps one numeric quota by a fixed amount per
-- unit purchased (`quota_field`/`quota_amount_per_unit`), or turns on one
-- boolean feature flag (`feature_flag`) -- never both, hence the check
-- constraint. `lms-api::entitlements` folds a tenant's purchased add-ons
-- into its resolved quotas/flags on top of its plan's own.

CREATE TABLE addons (
    id                       uuid PRIMARY KEY,
    code                     text NOT NULL UNIQUE,
    name                     text NOT NULL,
    description              text NOT NULL DEFAULT '',
    is_public                boolean NOT NULL DEFAULT true,
    monthly_price_cents      integer NOT NULL,
    currency                 text NOT NULL DEFAULT 'USD',
    -- Exactly one of these two is set.
    quota_field              text CHECK (quota_field IN (
                                 'max_students', 'max_staff', 'storage_gb',
                                 'live_participants', 'live_minutes_per_month',
                                 'max_custom_domains'
                             )),
    quota_amount_per_unit    integer,
    feature_flag             text,
    stripe_product_id        text,
    stripe_price_id          text,
    created_at               timestamptz NOT NULL DEFAULT now(),
    updated_at               timestamptz NOT NULL DEFAULT now(),
    CHECK (
        (quota_field IS NOT NULL AND quota_amount_per_unit IS NOT NULL AND feature_flag IS NULL)
        OR (quota_field IS NULL AND quota_amount_per_unit IS NULL AND feature_flag IS NOT NULL)
    )
);

-- What an organisation has purchased. Absence means zero.
CREATE TABLE organization_addons (
    organization_id  uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    addon_code       text NOT NULL REFERENCES addons (code),
    quantity         integer NOT NULL CHECK (quantity > 0),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, addon_code)
);

INSERT INTO addons (id, code, name, description, monthly_price_cents, quota_field, quota_amount_per_unit) VALUES
    (gen_random_uuid(), 'extra_seats', 'Extra seats', 'An additional 10 active students, per unit.', 500, 'max_students', 10),
    (gen_random_uuid(), 'extra_storage', 'Extra storage', 'An additional 10 GB of storage, per unit.', 300, 'storage_gb', 10),
    (gen_random_uuid(), 'extra_live_minutes', 'Extra live minutes', 'An additional 1,000 live-class minutes per month, per unit.', 200, 'live_minutes_per_month', 1000);
INSERT INTO addons (id, code, name, description, monthly_price_cents, feature_flag) VALUES
    (gen_random_uuid(), 'white_label_app', 'White-label app', 'Removes Modern LMS branding from the organisation''s own app.', 4900, 'white_label_app');
