-- Everything is free: no plans, subscriptions, add-ons, Stripe sync,
-- quotas or plan-gated feature flags. Drops the tables and the column
-- those features used. Earlier migrations that created them are kept
-- unchanged so databases that already applied them still migrate.

DROP TABLE IF EXISTS organization_addons;
DROP TABLE IF EXISTS addons;
DROP TABLE IF EXISTS tenant_feature_flags;
DROP TABLE IF EXISTS subscriptions;
DROP TABLE IF EXISTS plan_versions;
DROP TABLE IF EXISTS plans;

ALTER TABLE organizations DROP COLUMN IF EXISTS plan;
