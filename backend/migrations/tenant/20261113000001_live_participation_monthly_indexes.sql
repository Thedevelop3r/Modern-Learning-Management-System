CREATE INDEX live_participation_left_at_idx
    ON live_participation (left_at)
    WHERE left_at IS NOT NULL;

CREATE INDEX live_participation_open_joined_at_idx
    ON live_participation (joined_at)
    WHERE left_at IS NULL;
