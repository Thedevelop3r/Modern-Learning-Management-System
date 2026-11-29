<div align="center">

# 05 · SFU robustness and scale

![area](https://img.shields.io/badge/area-media--sfu-6366F1) ![size](https://img.shields.io/badge/size-L-EF4444) ![needs](https://img.shields.io/badge/needs-a%20test%20machine-64748B)

</div>

## Why

The in-house SFU forwards 1→100 at 1 Mbit/s on under a core, shards rooms
across cores and rewrites VP8 picture IDs. What it can't do yet is survive a
bad school network: a Wi-Fi blip drops the participant for good, and video
quality doesn't adapt to what each viewer's connection can take.

## What exists today

| Piece | Where |
|---|---|
| Engine (one per core), forwarding, simulcast layers | `backend/bins/media-sfu/src/engine.rs`, `layer.rs`, `selection.rs` |
| Rooms across shards | `shards.rs`, `cluster.rs` |
| Signalling over WebSocket | `signalling.rs`, protocol types in `backend/crates/live/src/protocol.rs` |
| Room tokens | `backend/crates/live/src/room_token.rs` |
| Metrics | `metrics.rs` (`/metrics`) |
| Load bot | `src/bin/sfu-bot.rs` (`--subscribers`, `--seconds`, `--video-kbps`) |
| Measurements and open steps | `docs/spikes/0001-live-sfu.md`, sections "Scaling" and "Next steps" |

## Plan

Each of these can be its own PR. Do them in this order.

### 1. Signalling heartbeats

- Add `Ping` and `Pong` messages to `protocol.rs`. The server pings every 10
  seconds and drops the session after 3 missed pongs, freeing its transports.
- The web client (`web/src/lib/live/`) answers pings, and treats 30 seconds
  of silence from the server as a disconnect.

### 2. Reconnect with ICE restart

- When the WebSocket drops but the room token is still valid, the client
  reconnects and sends `Rejoin { participant_id }` within a grace window
  (about 20 seconds). The server keeps the participant's publications for
  that window instead of tearing them down.
- On reconnect, renegotiate with an ICE restart, so a new network path (Wi-Fi
  to 4G) works without rejoining from scratch.
- Other participants must not see a leave and join for a blip under the
  grace window.

### 3. Room-token replay window

- Tokens are short-lived but can be used more than once while valid. Record
  each token's `jti` on first use (an in-memory set per shard, expired with
  the token), and refuse a second use, except a `Rejoin` from the same
  participant.

### 4. Congestion-driven layer selection

- Today, layers change on explicit `set_video_layer` requests or keyframe
  rules. Feed each subscriber's bandwidth estimate (TWCC feedback; str0m
  exposes it) into `selection.rs`. Step down a layer when the estimate drops
  below that layer's bitrate for about 2 seconds, and step up more slowly.
- Expose the chosen layer per subscriber in `/metrics`.

### 5. Benchmarks and cascading

- Re-run the scaling matrix from the spike doc on a dedicated 8-vCPU machine,
  with the bots on another machine. Update the tables.
- Only then design cascading between SFU nodes (a room spanning machines),
  reusing the in-process relay in `cluster.rs` as the model.

## Tests

- [ ] Unit: missed pongs close the session, and its transports are freed
- [ ] Unit: `Rejoin` inside the window keeps publications; outside it, the participant is removed
- [ ] Unit: a replayed token is refused
- [ ] Unit: the layer-selection state machine steps down and up on synthetic estimates (no sockets)
- [ ] Bot run: kill and restart a bot's socket mid-run; it resumes receiving within 5 seconds

## Done when

- [ ] A participant whose Wi-Fi drops for 10 seconds stays in the class, and others see no leave or join
- [ ] Viewers on a throttled link (netem: 500 kbit/s, 5% loss) get the low layer and keep playing
- [ ] `docs/spikes/0001-live-sfu.md` "Next steps" is updated with what's done, plus the new measurements
- [ ] fmt, clippy and the full test suite pass
