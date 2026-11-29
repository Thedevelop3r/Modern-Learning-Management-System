-- The rest of PLAN.md §9.3's own P1 admissions bullet, left open by P56
-- (application forms, document upload, review pipeline): entrance test
-- scheduling, merit lists and offer letters.
--
-- An entrance test slot and its score sit directly on `applications`, the
-- same "decision fields inline" shape `decided_by`/`decided_at` already
-- established there, since each application has at most one entrance
-- test. A merit list is just a ranking query over this score -- no new
-- table needed. An offer letter is the certificates/id-card machinery's
-- third `kind` (P51/P52's own precedent), issued to the new student
-- account `accept_application` already creates.

ALTER TABLE applications
    ADD COLUMN entrance_test_date       date,
    ADD COLUMN entrance_test_starts_at  time,
    ADD COLUMN entrance_test_ends_at    time,
    ADD COLUMN entrance_test_room       text,
    ADD COLUMN entrance_test_score      numeric(6, 2) CHECK (entrance_test_score >= 0),
    ADD CONSTRAINT applications_entrance_test_times_check
        CHECK (entrance_test_starts_at IS NULL OR entrance_test_ends_at IS NULL
               OR entrance_test_ends_at > entrance_test_starts_at);

ALTER TABLE certificate_templates DROP CONSTRAINT certificate_templates_kind_check;
ALTER TABLE certificate_templates ADD CONSTRAINT certificate_templates_kind_check
    CHECK (kind IN ('certificate', 'id_card', 'offer_letter'));

ALTER TABLE certificate_issuances DROP CONSTRAINT certificate_issuances_kind_check;
ALTER TABLE certificate_issuances ADD CONSTRAINT certificate_issuances_kind_check
    CHECK (kind IN ('certificate', 'id_card', 'offer_letter'));
