---
sidebar_position: 3
title: Live classes
---

# Live classes

## Why an in-house SFU

Modern LMS runs its own Selective Forwarding Unit (SFU) in Rust, built on [`str0m`](https://github.com/algesten/str0m) (a sans-IO WebRTC library), rather than depending entirely on a hosted video provider. [ADR 0006](./decisions) lays out why: classes need 100–500 interactive participants, must work behind school firewalls, need recording, and are expected to eventually power a live proctoring grid — all easier to build with full control over the media pipeline. The explicit fallback plan, if the in-house SFU wasn't production-ready by the Phase 2 gate, was to run self-hosted LiveKit behind the *same* signalling/token API — which is why the signalling protocol is deliberately independent of the SFU implementation.

## How a client joins a room

1. The client calls an authorization endpoint on `lms-api` — `POST /v1/live/rooms/{room}/join`, or one of the higher-level variants (`POST /v1/live-sessions/{id}/join`, `POST /v1/meetings/{id}/join`, a breakout-room join) depending on what kind of session it is.
2. `lms-api` checks the caller is allowed into that room (enrolment, role, waiting-room status — see [Backend → Auth & RBAC](/backend/auth-and-rbac)), then returns a **room token** (short-lived, signed with `live.room_token_secret` — a secret distinct from both the tenant and platform-staff JWT secrets), the signalling URL, and ICE server details (STUN, and time-limited TURN credentials from coturn).
3. The client connects to `media-sfu`'s signalling endpoint (`/v1/signal`, a WebSocket) presenting that room token, and negotiates WebRTC from there — `media-sfu` never sees a user's login credentials or the tenant database at all, only room tokens.

This split — `lms-api` decides *who may join*, `media-sfu` only moves media for whoever already has a valid token — keeps the SFU stateless with respect to the rest of the product and easy to scale or swap independently.

## Inside `media-sfu`

- One UDP socket per engine shard handles all WebRTC media; shard count defaults to one per CPU (`live.sfu.engine_threads`).
- **Forwarding limits** keep bandwidth bounded in a large room: by default the **top 3 loudest audio tracks** and the **9 most relevant video tracks** (hosts first, then recent speakers) are forwarded per room, not every participant's stream to every other participant. Set either to `0` to forward everyone (small rooms only).
- **Room spilling**: once a room's home shard holds more than `room_spill_after` participants (default 100), new viewers join the *least-loaded* shard instead, with the publisher's own shard relaying media across to them — this is how one room scales past a single shard's capacity.
- `RTP_FORWARDING` (default `true`) forwards RTP packets directly rather than depacketising and re-encoding per subscriber — cheaper, at the cost of less per-subscriber flexibility.
- Batches outgoing packets per `sendmmsg` syscall (`send_batch`, default 64) to reduce syscall overhead under load.

See [Deployment → Scaling the SFU](/deployment/scaling-the-sfu) for the operational tuning guide and the SFU spike report in the repository (`docs/spikes/0001-live-sfu.md`) for the original design and load-test measurements.

## What a live session supports

Beyond basic audio/video: a **waiting room** (host admits/denies each join request), **co-hosts**, **breakout rooms** (host assigns participants, or they self-select; everyone can be pulled back to the main room at once), **polls** (open/close/vote), and a **shared whiteboard**. Staff/parent-teacher **meetings** are a separate live-class *type* from scheduled class sessions — not tied to a course section — but share the same join/token/media machinery underneath.

## Observability

`media-sfu` is the **only** service that exposes a Prometheus `/metrics` endpoint (on the same port as signalling — restrict that path at the ingress). It reports room/participant/track gauges and counters for frames/bytes/syscalls/drops/disconnects per engine, plus a per-shard room-count gauge — the numbers you'd actually want when diagnosing a struggling room or deciding whether to add shards.
