-- Platform console: plan builder, per-tenant feature flags, and support
-- notes (PLAN.md §9.13/§11.5).
--
-- Versioning: editing a plan through the builder inserts a new
-- `plan_versions` snapshot rather than only mutating the live `plans` row,
-- and `subscriptions.plan_version` records which snapshot a subscriber is
-- on. This is what lets an existing subscriber stay on their own version
-- ("grandfathering") when the platform owner edits the plan later --
-- `subscriptions.plan_version` is only ever bumped by an explicit staff
-- migration action, never automatically by an edit.

ALTER TABLE plans ADD COLUMN feature_flags jsonb NOT NULL DEFAULT '{}'::jsonb;

CREATE TABLE plan_versions (
    id          uuid PRIMARY KEY,
    plan_id     uuid NOT NULL REFERENCES plans (id) ON DELETE CASCADE,
    version     integer NOT NULL,
    -- A full copy of the plan's editable fields at this version, so a
    -- grandfathered subscriber's limits can be read back even after the
    -- live `plans` row has moved on.
    snapshot    jsonb NOT NULL,
    created_by  uuid REFERENCES platform_staff (id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (plan_id, version)
);

-- Seed version 1 for every plan that already exists, from its current row.
INSERT INTO plan_versions (id, plan_id, version, snapshot)
SELECT
    gen_random_uuid(), id, 1,
    jsonb_build_object(
        'name', name, 'description', description, 'is_public', is_public,
        'sort_order', sort_order, 'highlight', highlight, 'trial_days', trial_days,
        'currency', currency, 'monthly_price_cents', monthly_price_cents,
        'max_students', max_students, 'max_staff', max_staff, 'storage_gb', storage_gb,
        'live_participants', live_participants,
        'live_minutes_per_month', live_minutes_per_month,
        'recordings_retention_days', recordings_retention_days,
        'max_custom_domains', max_custom_domains, 'feature_flags', feature_flags
    )
FROM plans;

ALTER TABLE subscriptions ADD COLUMN plan_version integer NOT NULL DEFAULT 1;

-- Per-organisation overrides of a boolean feature flag, on top of whatever
-- the organisation's plan grants -- e.g. turning SSO on early for a pilot
-- customer without moving them to a different plan. Absence of a row means
-- "use the plan's own value for this flag".
CREATE TABLE tenant_feature_flags (
    organization_id  uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    flag_key         text NOT NULL,
    enabled          boolean NOT NULL,
    updated_by       uuid REFERENCES platform_staff (id) ON DELETE SET NULL,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, flag_key)
);

-- Free-text internal notes platform staff leave on an organisation (support
-- tooling: a ticket/handoff trail visible only from the console).
CREATE TABLE organization_support_notes (
    id               uuid PRIMARY KEY,
    organization_id  uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    staff_id         uuid REFERENCES platform_staff (id) ON DELETE SET NULL,
    note             text NOT NULL CHECK (length(note) BETWEEN 1 AND 4000),
    created_at       timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX organization_support_notes_org_idx
    ON organization_support_notes (organization_id, created_at DESC);
