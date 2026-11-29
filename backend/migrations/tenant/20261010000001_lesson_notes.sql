-- Personal notes and bookmarks on lessons (PLAN.md §9.11's own P1 bullet).
-- Both are private to the user who made them -- not even a section's own
-- teacher can see a student's notes -- so neither table carries any
-- section/course-level visibility of its own; access is entirely "can this
-- user view the lesson at all" (content.rs's own `can_view`) plus row
-- ownership, checked in the API layer exactly like every other personal
-- (non-shared) record in this schema (e.g. `notifications`).

-- A free-text note on a lesson, optionally anchored to a moment in a video
-- recording (`timestamp_seconds`); a lesson may have any number of notes
-- from the same user, the same "many small entries over time" shape a
-- video-annotation feature needs. `timestamp_seconds` is null for a
-- lesson with no video (a `text`/`link`/`file` lesson) or a note that
-- isn't tied to one particular moment.
CREATE TABLE lesson_notes (
    id                 uuid PRIMARY KEY,
    lesson_id          uuid NOT NULL REFERENCES lessons (id) ON DELETE CASCADE,
    user_id            uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body               text NOT NULL CHECK (length(body) BETWEEN 1 AND 4000),
    timestamp_seconds  integer CHECK (timestamp_seconds >= 0),
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX lesson_notes_lesson_user_idx ON lesson_notes (lesson_id, user_id);
CREATE INDEX lesson_notes_user_idx ON lesson_notes (user_id, created_at);

-- Whether a user has bookmarked a lesson -- a single on/off marker per
-- user per lesson (unlike notes, there's only ever one), so a "my
-- bookmarks" library screen can list every bookmarked lesson across every
-- section a user has access to.
CREATE TABLE lesson_bookmarks (
    lesson_id    uuid NOT NULL REFERENCES lessons (id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (lesson_id, user_id)
);

CREATE INDEX lesson_bookmarks_user_idx ON lesson_bookmarks (user_id, created_at);
