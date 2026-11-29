# Spike 0001: live-class SFU on str0m

- **Status:** Phase 0 spike: prototype built and measured
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §7, [ADR 0006](../adr/0006-rust-sfu-with-livekit-fallback.md)

## Question

Can we forward one publisher to 30+ subscribers through our own Rust SFU on [`str0m`](https://github.com/algesten/str0m)? It must use our own signalling protocol and API-issued room tokens, so the client never depends on the SFU implementation.

**Answer: yes, for the spike target.** One engine thread forwarded 1 → 30 at 1 Mbit/s with no loss, using 0.19 CPU cores. It forwarded 1 → 60 without dropping anyone, but was already degrading. The measurements show where the design has to change before 100–500-person classes: multi-core engine, RTP-mode forwarding and last-N.

## What was built

| Piece | Location | Role |
|---|---|---|
| Protocol, room tokens, TURN credentials | `backend/crates/live` (`mlms-live`) | Shared by API, SFU and bots |
| SFU engine + signalling | `backend/bins/media-sfu` | UDP media engine; WebSocket `GET /v1/signal` |
| Join endpoint | `lms-api` `POST /v1/live/rooms/{room}/join` | Room token + signalling URL + STUN/TURN servers |
| Load bot | `media-sfu` `sfu-bot` binary, `bot` module | Headless str0m participants over the real protocol |
| Dev test page | `http://localhost:8090/dev` (`local` only) | Browser publish/subscribe with simulcast |

Automated coverage:

- **`media-sfu/tests/fanout.rs`**, with bots over localhost UDP:
  - 1 publisher → 5 subscribers;
  - an organisation with the same room name receives nothing;
  - viewers can't publish;
  - bad tokens are rejected;
  - rooms clean up.
- **`lms-api` end-to-end test:** join issues a verifiable room token.
- **Unit tests** for layer selection, timestamp rewriting, tokens, TURN credentials and protocol encoding.

## Design

### Transports and signalling (protocol v0)

Each participant has up to two WebRTC transports:

- **Publisher:** the client offers and the SFU answers. Only `host` and `speaker` roles may open it.
- **Subscriber:** the SFU offers whenever forwarded tracks change, and the client answers. A data channel is included in the first offer, so ICE and DTLS connect before any media exists.

Offers flow one way per transport, so there is no glare. A viewer, which will be most people in a large class, needs only one transport.

| Client → SFU | SFU → client |
|---|---|
| `join {token}` (first message) | `joined {participant_id, role, participants, tracks}` |
| `publish_offer {sdp}` | `publish_answer {sdp}` |
| `subscribe_answer {sdp}` | `subscribe_offer {sdp, mids}` (m-line → track) |
| `set_video_layer {layer}` | `participant_joined` / `participant_left` |
| `leave` | `track_published` / `track_unpublished` |
| | `error {code, message}` |

- **Stream ids:** the SFU sets each forwarded stream's id to the publisher's participant id, and clients group tracks by it.
- **Mids:** `mids` maps subscriber m-lines to track ids for later features, such as telling screen share apart from camera.

### Security and tenancy

- **Tokens:** room tokens are HS256 JWTs with their own secret (`live.room_token_secret`) and `aud = mlms-live`. They live 60 s and are verified only at `join`.
  - An SFU node never holds the API's access-token key.
  - A test proves that neither token type is accepted in place of the other.
- **Room isolation:** the room key is `{tenant_id}/{room}`, so equal room names in different organisations never share media.
- **TURN:** credentials use coturn's REST scheme (`{expiry}:{user}`, HMAC-SHA1), so no per-user state is stored.

### Engine

- **Threading:** one Tokio task owns the UDP socket and every str0m `Rtc`. Signalling tasks talk to it through a command channel.
- **ICE:** ICE-lite with a single announced host candidate. Clients perform the connectivity checks.
- **Packet routing:** each datagram goes to the transport that `accepts` it. A per-source-address cache avoids scanning every transport.
- **Forwarding** is frame-level: str0m depacketises, and the SFU writes into each subscriber's `Writer`.
- **Simulcast** (`l`/`m`/`h`): each subscription follows the subscriber's preferred layer.
  - It switches only on a keyframe of the new layer.
  - Before any layer is chosen, the first keyframe on any layer is taken.
  - RTP media time is rewritten on a switch so the outgoing stream stays continuous.
- **Keyframes:** requested when a video subscription opens, when a subscriber sends PLI/FIR, and when input is non-contiguous. Throttled to one request per track and layer every 500 ms.

## Measurements

**Setup:**

- Machine: a 4-core / 8-thread laptop CPU.
- Release builds, over loopback. The SFU and all bots ran on the same machine.
- Bots send synthetic Opus (50 fps) and VP8 (30 fps, keyframe every 2 s). Payloads have real frame tags and sizes but aren't decodable.
- CPU is the SFU process's user+system time, averaged over the ~23 s run.

| Subscribers | Video bitrate | Got video | Video fps avg (min) | Audio fps avg | First media p50 / p95 | Keyframe requests | SFU CPU | Bots CPU |
|---|---|---|---|---|---|---|---|---|
| 30 | 1 Mbit/s | 30/30 | 29.9 (29.9) | 49.9 | 58 / 75 ms | 2 | **0.19 cores** | 0.34 cores |
| 60 | 1 Mbit/s | 60/60 | 29.0 (28.4) | 40.4 | 909 / 3,859 ms | 21 | 0.83 cores | 1.6 cores |
| 100 | 300 kbit/s | 100/100 | 26.6 (25.0) | 33.3 | 1,424 / 5,567 ms | 37 | 0.87 cores | 1.9 cores |
| 100 | 1 Mbit/s | 97/100 | 22.9 (21.9) | 22.2 | 462 / 1,914 ms | 37 | 0.97 cores (saturated) | 2.0 cores |

After every run the SFU reported 0 rooms, 0 participants and 0 tracks; there were no UDP send errors.

**Caveats:**

- An earlier exploratory run at 30 subscribers measured 0.6 cores. The controlled run above did not reproduce that.
- Bots compete with the SFU for the same 4 physical cores, so the degradation points are pessimistic for the SFU.
- Loopback has no loss or jitter; NACK/RTX behaviour under real networks is untested.

## Scaling work (after the spike)

**Correction:** the table above overstates the SFU's limit. The SFU and bots were unpinned on a power-saving, thermally throttled laptop. Back-to-back runs varied up to 2×, and the bots starved the engine thread.

The work below used new engine counters in `/dev/stats` (wakeups, timer inputs, polls, packets, send syscalls, per-phase seconds), with the SFU pinned to CPUs 0,4 and bots on the other cores.

| Change | Evidence |
|---|---|
| **Instrumentation** | Loops over all participants are cheap (~1.5k wakeups/s at 60 subscribers). About 70% of engine time is draining transport output: str0m packetising, SRTP and `sendto`. On loopback, half of that is the send syscall. |
| **Pinned re-measure** | 1→100 at 1 Mbit/s: the SFU forwarded every frame (8,012/s = 80 per subscriber) at 0.62 cores. The ~10% audio loss seen by bots was kernel `RcvbufErrors` (84k drops, 212 KB default buffers), not the SFU. |
| **UDP buffers** (`live.sfu.udp_buffer_bytes`, default 4 MiB) | 0 kernel drops at 30 and 60 subscribers, down from tens of thousands. |
| **Batched sends** (`sendmmsg`, `live.sfu.send_batch`, default 64) | A/B, three alternating rounds at 1→100 and 1 Mbit/s. **Batched:** 6,650–8,025 frames/s out, 16–49 µs of engine time per packet, 0–5k drops, bots 25–30 video fps. **Unbatched:** 5,450–5,640 frames/s, 67 µs/packet, 9–13k drops, bots 20–23 fps. About 45 packets per syscall. |
| **Engine shards** (`live.sfu.engine_threads`, 0 = one per CPU) | One OS thread, current-thread runtime and UDP socket per shard, on consecutive ports. A room lives on one shard chosen by hashing its key, and participant ids carry the shard. Rooms now use all cores; a single room is still bound to one core. Covered by an integration test with two rooms on two shards; not yet benchmarked, because the laptop ran out of memory running the multi-room bot load. |
| **One room across shards** (`live.sfu.room_spill_after`, default 100) | Hosts and speakers join the room's home shard; viewers do too until it holds that many members, then join the shard with the fewest. A shared room directory holds membership and tracks. The publisher's shard relays frames (reference-counted, bounded queue, drops counted) to shards with members, and keyframe requests route back by participant id. Covered by a test with 1 host and 6 viewers on 2 shards; not yet benchmarked. |
| **RTP-mode forwarding** (`live.sfu.rtp_forwarding`, default on) | Publisher RTP packets are forwarded as they arrive. Per subscription, the payload type is mapped and sequence numbers and timestamps are rewritten on simulcast switches. Layer switches happen at keyframe starts (VP8 descriptor, H.264 NAL types), and codecs are narrowed to Opus, VP8 and H.264. **A/B**, 3 alternating rounds, 1→60 at 1 Mbit/s, one pinned engine thread: RTP mode took 17.9 / 48.4 / 49.3 µs of engine time per packet, frame mode 54.6 / 59.6 / 56.0. Excluding the send syscall, engine work fell from 0.15–0.17 to 0.03–0.07 s/s. Both modes: about 10,700 packets/s, 30/50 fps at every bot, 0 kernel drops. The send syscall is now the largest cost. |
| **Top-N audio, last-N video** (`live.sfu.top_n_audio` 3, `live.sfu.last_n_video` 9) | The publishing shard smooths each audio track's level from the audio-level extension and re-selects every 250 ms. Audio: the loudest N, plus tracks that never report a level. Video: tracks of N participants, hosts first, then most recent speech, then join order. Unselected media is dropped before forwarding or relaying (`selection_drops`); resumed video requests a keyframe. Clients get `active_speakers`, `video_paused` and `video_resumed`; late joiners receive the current state. Tested with a loud and a quiet speaker at limits of one each. |

## Findings

1. **str0m is a workable base.** ICE-lite, DTLS-SRTP, simulcast receive, SDP renegotiation, data channels and keyframe requests all worked in our own event loop without touching str0m internals.
2. **The bottleneck is one engine thread.** CPU climbs with (subscribers × frames). Beyond ~0.8 cores, frames are delayed or lost: audio fps drops, keyframe requests rise, and joins slow because negotiation shares the loop with media.
3. **Frame-level forwarding costs more than necessary.** Each frame is depacketised once, then packetised and encrypted per subscriber.
4. **Clean-up and isolation behave correctly under load:**
   - no leaked rooms or participants after runs;
   - no media across organisations;
   - role checks enforced by the SFU.
5. **Not verified at the time of the spike:** real camera media from a browser through the SFU. This was later verified with the web app's meeting room (see CHANGELOG.md, 2026-11-16).

## Next steps

Ordered by risk to the 100–500-participant target.

1. **Multi-core engine:**
   - *Done:* rooms are sharded across per-core engine threads, one port per shard.
   - *Done:* one room spans shards, with viewers spilling onto the least-loaded shard and media relayed in-process.
   - *Remaining:* benchmark it on a machine that can run the bot load, and extend the same relay to cascading between nodes. Keep negotiation off the media hot path.
2. **RTP-mode forwarding:** *done*; see the scaling table. VP8 PictureID/TL0PICIDX rewriting on layer switches is done too. Remaining: a real-browser simulcast check.
3. **Last-N video and top-N audio:** *done* (see the scaling table). The web app and the dev page outline speakers and show paused video. Remaining: tuning the thresholds with real classes.
4. **Congestion-driven layer selection:** use TWCC/BWE estimates per subscriber in addition to `set_video_layer`.
5. **Moderation:** *done*: raise hand, host promotes/demotes speakers, mutes and removes participants (SFU and web app).
6. **Robustness:** *partly done*: Prometheus `/metrics` and bounded per-participant signalling queues with slow-consumer disconnect. Remaining: signalling heartbeats, reconnect with ICE restart, and a room-token replay window.
7. **Operations:** Prometheus metrics per node and room (replacing `/dev/stats`), a Redis room directory, and cascading between nodes.
8. **Recording** as a hidden `media-worker` participant.
9. **Device and network matrix:**
   - desktop and phone browsers against a remote SFU;
   - netem loss and jitter;
   - TURN over UDP/TCP/TLS 443 from a restrictive school network.
10. **Re-measure** on a dedicated 8-vCPU node, with bots on separate machines.

## Decision

Continue with the in-house SFU (ADR 0006 unchanged). Revisit the LiveKit fallback if the engine can't meet this target: with steps 1–3 done, one 8-vCPU node forwards a 500-participant room with last-N (≈ 500 × (1 teacher layer + ~9 thumbnails + audio)) without frame loss.

## Reproduce

```sh
cd backend
cargo test -p media-sfu                                   # fan-out, roles, isolation
MLMS_LIVE__SFU__ANNOUNCE_IP=127.0.0.1 cargo run --release --bin media-sfu
cargo run --release --bin sfu-bot -- --subscribers 30 --seconds 20 --video-kbps 1000
curl -s localhost:8090/dev/stats                          # rooms, frames, CPU seconds
```
