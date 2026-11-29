-- Real live-class usage metering (PLAN.md §11.4): one row per join, so live
-- minutes actually used can be computed as sum(left_at - joined_at) instead
-- of the session-count stand-in `platform-api::organizations::organization_usage`
-- and `lms-api::quotas.rs` have both had to document as a gap until now.
-- `left_at` stays NULL for a join whose leave was never reported (a crash,
-- a force-closed app, or simply a client that predates this). Readers cap
-- such rows at four hours so a stuck-open row cannot inflate usage forever.
CREATE TABLE live_participation (
    id          uuid PRIMARY KEY,
    -- A room name: an ad-hoc room, a breakout room name, a live_sessions
    -- id, or a meetings id, matching whatever `mlms_live::RoomGrant.room`
    -- was issued for that join -- this table doesn't need to know which.
    room        text NOT NULL,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    joined_at   timestamptz NOT NULL DEFAULT now(),
    left_at     timestamptz
);

CREATE INDEX live_participation_room_idx ON live_participation (room);
CREATE INDEX live_participation_user_idx ON live_participation (user_id);
CREATE INDEX live_participation_joined_at_idx ON live_participation (joined_at);
