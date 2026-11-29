-- Live class v2 features (PLAN.md §9.6's own P1 bullet: "Whiteboard, polls,
-- breakout rooms, ... waiting room, co-hosts" -- captions and attendance
-- auto-capture, the bullet's other two clauses, are already done). Each
-- piece is scoped to a `live_sessions` row (Phase E's scheduling entity),
-- not the section, since these are per-class-meeting artefacts.

-- A user who gets `live_session.host`-level treatment for one specific
-- session without holding that permission at the section itself -- the
-- teacher's own guest co-presenter, an assisting TA, etc.
CREATE TABLE live_session_cohosts (
    session_id  uuid NOT NULL REFERENCES live_sessions (id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    added_by    uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    added_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, user_id)
);

-- A join request held for a host/co-host to admit or deny, when the
-- session's own `lobby_enabled` is on. A missing row means "hasn't asked
-- yet"; a real row's own `status` is the ongoing answer.
CREATE TABLE live_session_waiting (
    session_id    uuid NOT NULL REFERENCES live_sessions (id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    status        text NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'admitted', 'denied')),
    requested_at  timestamptz NOT NULL DEFAULT now(),
    decided_at    timestamptz,
    decided_by    uuid REFERENCES users (id) ON DELETE SET NULL,
    PRIMARY KEY (session_id, user_id)
);

CREATE TABLE live_session_polls (
    id          uuid PRIMARY KEY,
    session_id  uuid NOT NULL REFERENCES live_sessions (id) ON DELETE CASCADE,
    question    text NOT NULL CHECK (length(question) BETWEEN 1 AND 500),
    -- At least two options, each 1-200 characters; validated again in Rust
    -- since a CHECK can't easily walk a jsonb array's own elements.
    options     jsonb NOT NULL,
    is_open     boolean NOT NULL DEFAULT true,
    created_by  uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX live_session_polls_session_idx ON live_session_polls (session_id, created_at);

-- One vote per user per poll; changing a vote overwrites it.
CREATE TABLE live_session_poll_votes (
    poll_id       uuid NOT NULL REFERENCES live_session_polls (id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    option_index  smallint NOT NULL CHECK (option_index >= 0),
    voted_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (poll_id, user_id)
);

-- A shared whiteboard's strokes for one session, append-only during class;
-- a host/co-host can clear it. Each row is one stroke (or other drawn
-- object) as the client's own tool produced it -- the server never
-- interprets `data`, only stores and replays it in order.
CREATE TABLE live_session_whiteboard_strokes (
    id               uuid PRIMARY KEY,
    session_id       uuid NOT NULL REFERENCES live_sessions (id) ON DELETE CASCADE,
    author_user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    data             jsonb NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX live_session_whiteboard_strokes_session_idx
    ON live_session_whiteboard_strokes (session_id, created_at);

-- Which breakout room (a plain 1-based number, labelled client-side as
-- "Room {n}") each participant is currently assigned to for a session. No
-- assignment means they stay in the main room. Replaced wholesale by the
-- host each time breakout rooms are (re)formed, rather than edited one at
-- a time.
CREATE TABLE live_session_breakout_assignments (
    session_id   uuid NOT NULL REFERENCES live_sessions (id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    room_number  smallint NOT NULL CHECK (room_number BETWEEN 1 AND 50),
    PRIMARY KEY (session_id, user_id)
);
