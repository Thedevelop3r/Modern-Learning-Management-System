-- `subscriptions.organization_id` was the only FK to `organizations(id)`
-- without `ON DELETE CASCADE` (every sibling table -- tenant_resources,
-- domains, signup_verifications, plan_builder's own tables, addons,
-- tenant_migration_status -- already cascades). Surfaced by a real e2e
-- failure: signup.rs's own cleanup of an expired, never-provisioned
-- signup (`DELETE FROM organizations ... WHERE status = 'pending_verification'`)
-- 500s with a foreign-key violation once a subscription row exists for
-- that organisation -- and one always does, inserted at signup time
-- alongside the organisation row itself, long before provisioning.

ALTER TABLE subscriptions DROP CONSTRAINT subscriptions_organization_id_fkey;
ALTER TABLE subscriptions ADD CONSTRAINT subscriptions_organization_id_fkey
    FOREIGN KEY (organization_id) REFERENCES organizations (id) ON DELETE CASCADE;
