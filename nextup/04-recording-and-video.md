<div align="center">

# 04 · Live-class recording and video transcoding

![area](https://img.shields.io/badge/area-media--sfu%20%2B%20workers-6366F1) ![size](https://img.shields.io/badge/size-L-EF4444) ![needs](https://img.shields.io/badge/needs-ffmpeg-64748B)

</div>

## Why

A live session can be created with `recording_enabled: true`, but nothing
records it. Uploaded lesson videos have a transcode-to-HLS job, but it has
never run anywhere: no image ships `ffmpeg`, so every job ends as
"ffmpeg is not configured".

There are two parts to this guide. **Part A** is small: ship ffmpeg and prove
the transcoder works. **Part B** is large: record live classes into the same
pipeline.

## What exists today

| Piece | Where |
|---|---|
| Transcode job (`video_transcode`), enqueued on upload | `backend/bins/lms-api/src/content.rs` (the `VIDEO_TRANSCODE` constant) |
| The worker that runs ffmpeg and writes an HLS ladder | `process_video_transcode` in `backend/bins/workers/src/lib.rs` |
| Status table | `lesson_video_transcodes` (`pending`, `ready` or `failed`, plus `manifest_key`) |
| Playback API | `GET /v1/lessons/{id}/hls`, `/v1/lesson-playback/{id}/manifest`, `/segments/{name}` |
| Setting | `transcode.ffmpeg_path` (env `MLMS_TRANSCODE__FFMPEG_PATH`) |
| The recording flag | `live_sessions.recording_enabled` (`lms-api/src/live_sessions.rs`) |
| The SFU | `backend/bins/media-sfu/` (`engine.rs`, `signalling.rs`, `shards.rs`) |
| The design note | `docs/spikes/0001-live-sfu.md`, next step 8: "Recording as a hidden `media-worker` participant" |

## Part A: ship and verify the transcoder

1. In `infra/docker/backend.Dockerfile`, install ffmpeg in the **workers**
   runtime stage only (`apt-get install -y --no-install-recommends ffmpeg`),
   so the other images stay small.
2. In `infra/docker/compose.yaml`, set
   `MLMS_TRANSCODE__FFMPEG_PATH: /usr/bin/ffmpeg` on `workers`.
3. Upload a short MP4 as a lesson through the web app. Watch the worker log,
   then check that `GET /v1/lessons/{id}/hls` reports `ready` and the lesson
   plays in the browser.
4. Read `process_video_transcode`'s doc comment: it lists what has never been
   exercised. Fix what breaks, and update the comment to say what you
   verified, and on which ffmpeg version.
5. Add an integration test gated on ffmpeg being present. Skip it with a
   clear message when `which ffmpeg` fails, so local test runs without FFmpeg still pass.

## Part B: record live classes

### Design (agree on this in the issue before coding)

```
             ┌──────────── media-sfu ────────────┐
publisher ──▶│ room ──▶ forward ──▶ subscribers  │
             │      └─▶ recorder subscriber ─────┼──▶ RTP ──▶ ffmpeg ──▶ HLS ──▶ tenant bucket
             └───────────────────────────────────┘
```

- **A hidden subscriber.** The recorder joins the room as a participant that
  never appears in the participant list and never publishes. It subscribes
  to the active speaker's video and to mixed (or top-N) audio.
- **Where it runs.** Either a new `media-worker` binary next to the SFU, or a
  mode of `bins/workers`. Keep it out of the SFU's engine threads: recording
  must never slow forwarding.
- **Output.** Write RTP to ffmpeg (via SDP), have ffmpeg write HLS segments,
  then upload them to the tenant's bucket under `recordings/{session_id}/`.
  Then reuse Part A's playback endpoints, or add
  `/v1/live-sessions/{id}/recording`.

### Steps

1. Protocol: add a `recorder` role to the room token
   (`backend/crates/live/src/room_token.rs`) that only the backend can mint.
   The SFU must refuse it from browsers.
2. SFU: hide recorder participants from `ParticipantJoined` and other
   presence messages (`crates/live/src/protocol.rs`, `media-sfu/src/signalling.rs`).
3. Recorder: when a session with `recording_enabled` starts, enqueue a job;
   it joins, records until the room empties or the session ends, then
   finalises and uploads.
4. Consent: show a visible "Recording" badge to everyone in the room while
   it runs (`web/src/app/live/[sessionId]`).
5. Storage: recordings count against nothing (everything is free), but add a
   retention setting per organisation, and a delete button for admins.

## Tests

- [ ] Part A: the ffmpeg-gated integration test turns a 3-second clip into a manifest and segments
- [ ] Part B: SFU unit test: recorder participants are invisible to other participants
- [ ] Part B: SFU test with the load bot (`sfu-bot`) as publisher, where the recorder receives frames
- [ ] Part B: manual check in a real browser: record a 2-minute class and play it back

## Done when

- [ ] Uploaded lesson videos play as HLS in the Compose stack
- [ ] A class created with recording on produces a playable recording, with a badge visible during the class
- [ ] Admins can delete recordings
- [ ] `docs-site/architecture-docs/live-classes.md` and the users' live-classes page describe recording
