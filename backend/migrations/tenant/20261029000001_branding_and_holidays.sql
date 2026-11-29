-- Organisation branding and a holidays calendar (PLAN.md §9.2's own P0
-- bullet: "Organisation profile, branding, campuses, departments, academic
-- years & terms, holidays calendar"). Branding lives on the existing
-- singleton `organization_profile` row alongside its `code` column; the
-- logo itself is an object in the tenant's own bucket under
-- `org/branding/` (PLAN.md §11.1), so only its key is stored here.

ALTER TABLE organization_profile
    ADD COLUMN logo_object_key    text,
    ADD COLUMN logo_content_type  text,
    ADD COLUMN primary_color      text CHECK (primary_color ~ '^#[0-9a-fA-F]{6}$'),
    ADD COLUMN secondary_color    text CHECK (secondary_color ~ '^#[0-9a-fA-F]{6}$');

CREATE TABLE holidays (
    id                uuid PRIMARY KEY,
    name              text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    starts_on         date NOT NULL,
    ends_on           date NOT NULL,
    -- Repeats on the same month/day every year (e.g. a national day),
    -- rather than a one-off closure tied to a specific year.
    recurring_yearly  boolean NOT NULL DEFAULT false,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_on >= starts_on)
);

CREATE INDEX holidays_starts_on_idx ON holidays (starts_on);
