-- Custom fields on staff/student profiles (PLAN.md §9.2's own P1 bullet):
-- an organisation defines extra fields it wants to track per person --
-- there's no way to anticipate every school's own record-keeping needs
-- otherwise. Definitions are org-wide data (`org.settings.manage`, the
-- same "how this organisation is configured" trust every other org-level
-- setting already uses); a value belongs to one subject and is gated the
-- same way viewing/editing that subject already is.
CREATE TABLE custom_field_definitions (
    id         uuid PRIMARY KEY,
    -- 'staff' or 'student'.
    applies_to text NOT NULL CHECK (applies_to IN ('staff', 'student')),
    label      text NOT NULL CHECK (length(label) BETWEEN 1 AND 100),
    -- 'text', 'number', 'date' or 'select'.
    field_type text NOT NULL CHECK (field_type IN ('text', 'number', 'date', 'select')),
    -- Only for 'select'; null otherwise.
    options    text[],
    position   integer NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX custom_field_definitions_applies_to_idx
    ON custom_field_definitions (applies_to, position);

CREATE TABLE custom_field_values (
    definition_id   uuid NOT NULL REFERENCES custom_field_definitions (id) ON DELETE CASCADE,
    subject_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    value           text NOT NULL,
    updated_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (definition_id, subject_user_id)
);

CREATE INDEX custom_field_values_subject_idx ON custom_field_values (subject_user_id);
