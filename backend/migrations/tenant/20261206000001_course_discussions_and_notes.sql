-- Per-section Q&A discussions, replies (with instructor endorsement), and personal lesson notes/bookmarks.
CREATE TABLE section_discussions (
    id             UUID PRIMARY KEY,
    section_id     UUID NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    author_user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title          TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    body           TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 5000),
    resolved       BOOLEAN NOT NULL DEFAULT false,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX section_discussions_section_idx
    ON section_discussions (section_id, created_at DESC);

CREATE TABLE section_discussion_replies (
    id             UUID PRIMARY KEY,
    discussion_id  UUID NOT NULL REFERENCES section_discussions (id) ON DELETE CASCADE,
    author_user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body           TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 5000),
    endorsed       BOOLEAN NOT NULL DEFAULT false,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX section_discussion_replies_disc_idx
    ON section_discussion_replies (discussion_id, created_at ASC);

CREATE TABLE student_lesson_notes (
    user_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    lesson_id  UUID NOT NULL REFERENCES lessons (id) ON DELETE CASCADE,
    note       TEXT NOT NULL DEFAULT '' CHECK (length(note) <= 10000),
    bookmarked BOOLEAN NOT NULL DEFAULT false,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, lesson_id)
);
