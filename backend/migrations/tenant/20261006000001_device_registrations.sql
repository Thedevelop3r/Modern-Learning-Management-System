-- Push notification device registry (PLAN.md §9.10's "in-app + email + push"
-- announcements bullet). A token is unique across the tenant: re-registering
-- the same device (a fresh FCM/APNs token after a reinstall, or a different
-- account signing in on the same device) simply repoints it, matching how a
-- real device only ever wants the newest owner to receive its pushes.
CREATE TABLE device_registrations (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    platform    text NOT NULL CHECK (platform IN ('ios', 'android', 'web')),
    token       text NOT NULL CHECK (length(token) BETWEEN 1 AND 4096),
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX device_registrations_token_key ON device_registrations (token);
CREATE INDEX device_registrations_user_idx ON device_registrations (user_id);
