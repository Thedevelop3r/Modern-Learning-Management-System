-- ID cards (PLAN.md §9.2's own P1 bullet's other named document type,
-- alongside certificates): the same template/issuance/verification
-- machinery, distinguished only by `kind` -- an ID card is a different
-- physical layout (portrait, small), not a different data model.

ALTER TABLE certificate_templates
    ADD COLUMN kind text NOT NULL DEFAULT 'certificate'
        CHECK (kind IN ('certificate', 'id_card'));

ALTER TABLE certificate_issuances
    ADD COLUMN kind text NOT NULL DEFAULT 'certificate'
        CHECK (kind IN ('certificate', 'id_card'));
