-- Finance: fee structures and invoices (PLAN.md §9.12's P1 "Finance" item —
-- fee structures, invoices, fee status, defaulter lists; payments themselves
-- are P2, so an invoice's "paid" state is recorded by staff, not collected
-- through this codebase). `finance.manage` and the `finance_officer` system
-- role have existed since the very first RBAC slice with nothing behind
-- them yet — this is that module.

-- What a program's students owe for a term: a named amount ("Tuition",
-- "Transport", ...) due on a date. `program_id` NULL means organisation-wide
-- (every active student, not just one program's).
CREATE TABLE fee_structures (
    id          uuid PRIMARY KEY,
    program_id  uuid REFERENCES programs (id) ON DELETE CASCADE,
    term_id     uuid NOT NULL REFERENCES terms (id) ON DELETE CASCADE,
    category    text NOT NULL CHECK (length(category) BETWEEN 1 AND 100),
    amount      numeric(12, 2) NOT NULL CHECK (amount > 0),
    due_on      date NOT NULL,
    created_by  uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX fee_structures_program_term_idx ON fee_structures (program_id, term_id);
CREATE INDEX fee_structures_term_idx ON fee_structures (term_id);

-- One student's bill: either generated from a fee structure (bulk, one row
-- per matching active student) or ad-hoc (a one-off charge, `fee_structure_id`
-- NULL — a late fee, a uniform, anything not covered by a standing structure).
CREATE TABLE invoices (
    id                uuid PRIMARY KEY,
    student_user_id   uuid NOT NULL REFERENCES students (user_id) ON DELETE CASCADE,
    term_id           uuid NOT NULL REFERENCES terms (id) ON DELETE CASCADE,
    fee_structure_id  uuid REFERENCES fee_structures (id) ON DELETE SET NULL,
    description       text NOT NULL CHECK (length(description) BETWEEN 1 AND 200),
    amount            numeric(12, 2) NOT NULL CHECK (amount > 0),
    due_on            date NOT NULL,
    status            text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'paid', 'waived')),
    paid_on           date,
    paid_note         text CHECK (length(paid_note) <= 500),
    created_by        uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX invoices_student_term_idx ON invoices (student_user_id, term_id);
-- A defaulter list scans exactly this shape: unpaid and (usually) overdue.
CREATE INDEX invoices_status_due_idx ON invoices (status, due_on);
-- One invoice per fee structure per student: a second "generate invoices"
-- run on the same structure is a no-op for students it already billed,
-- matching `promotion.rs::promote_level`'s own `ON CONFLICT DO NOTHING` bulk
-- pattern.
CREATE UNIQUE INDEX invoices_structure_student_key
    ON invoices (fee_structure_id, student_user_id)
    WHERE fee_structure_id IS NOT NULL;
