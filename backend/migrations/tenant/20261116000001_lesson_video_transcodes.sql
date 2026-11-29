-- Video transcoding to HLS for uploaded lesson videos (Item 10, PLAN.md
-- §9.5's own "Uploaded recorded lectures (HLS streaming, resume position,
-- speed control)"). One row per `file`-kind lesson whose content_type
-- starts with `video/`; `bins/workers` fills in `status`/`manifest_key`/
-- `error` once it has actually attempted (or given up on) a transcode --
-- see `bins/workers`' own module doc comment for why the real ffmpeg
-- invocation has never been exercised in any sandbox this project has run
-- in.

CREATE TABLE lesson_video_transcodes (
    id            uuid PRIMARY KEY,
    lesson_id     uuid NOT NULL UNIQUE REFERENCES lessons (id) ON DELETE CASCADE,
    status        text NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'ready', 'failed')),
    -- The HLS manifest's own object key once ready, e.g.
    -- "sections/{id}/content/{lesson_id}/hls/index.m3u8".
    manifest_key  text,
    error         text,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);
