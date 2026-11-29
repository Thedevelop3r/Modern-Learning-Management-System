-- Library (PLAN.md §9.12's own P2 bullet): a catalogue of physical books
-- and digital resources, with copies of a physical item issued to and
-- returned by students -- the `librarian` system role (seeded empty back
-- in the original RBAC migration) finally gets a permission to hold.
UPDATE roles SET permissions = '{library.manage}', updated_at = now()
WHERE key = 'librarian' AND system;

CREATE TABLE library_items (
    id               uuid PRIMARY KEY,
    title            text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    author           text,
    isbn             text,
    -- 'book': physical copies, issued/returned below. 'digital': a link,
    -- no copies to track -- always "available".
    kind             text NOT NULL CHECK (kind IN ('book', 'digital')),
    total_copies     integer NOT NULL DEFAULT 1 CHECK (total_copies >= 0),
    available_copies integer NOT NULL DEFAULT 1 CHECK (available_copies >= 0),
    digital_url      text,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    CHECK (available_copies <= total_copies)
);

CREATE INDEX library_items_title_idx ON library_items (title);

CREATE TABLE library_loans (
    id               uuid PRIMARY KEY,
    item_id          uuid NOT NULL REFERENCES library_items (id) ON DELETE CASCADE,
    student_user_id  uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    issued_at        timestamptz NOT NULL DEFAULT now(),
    due_at           date NOT NULL,
    -- null while the copy is still out.
    returned_at      timestamptz,
    issued_by        uuid REFERENCES users (id) ON DELETE SET NULL
);

CREATE INDEX library_loans_student_idx ON library_loans (student_user_id);
CREATE INDEX library_loans_item_idx ON library_loans (item_id);
CREATE INDEX library_loans_open_idx ON library_loans (item_id) WHERE returned_at IS NULL;
