-- Fuller self-serve signup form (PLAN.md §9.1): organisation size and a
-- contact phone number, plus a durable record that the admin accepted the
-- Terms of Service and Data Processing Addendum current at signup time.
-- Both must be accepted before an organisation can be created, so the
-- columns are NOT NULL.

ALTER TABLE organizations
    ADD COLUMN size_band        text NOT NULL DEFAULT '1-100'
                                CHECK (size_band IN ('1-100', '101-500', '501-2000', '2000+')),
    ADD COLUMN contact_phone    text NOT NULL DEFAULT '',
    ADD COLUMN terms_version    text NOT NULL DEFAULT '',
    ADD COLUMN terms_accepted_at timestamptz,
    ADD COLUMN dpa_version      text NOT NULL DEFAULT '',
    ADD COLUMN dpa_accepted_at  timestamptz;

ALTER TABLE organizations ALTER COLUMN size_band DROP DEFAULT;
ALTER TABLE organizations ALTER COLUMN contact_phone DROP DEFAULT;
