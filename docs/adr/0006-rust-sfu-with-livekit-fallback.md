# 0006. Own Rust SFU for live classes, LiveKit as fallback

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §7

## Context

Live classes and meetings are core to the product. The project calls for its own Rust real-time backend. Classes must support **100–500 interactive participants**, work behind school firewalls, be recorded, and later power the live proctoring grid.

## Decision

- Build a **Selective Forwarding Unit (SFU)** in Rust on **`str0m`** (sans-IO WebRTC), deployed as `media-sfu` on dedicated nodes with host networking.
- Signalling runs over WebSockets in `realtime-gateway` using **our own protocol**; clients receive short-lived room tokens from the API. The web client depends on this protocol, not on the SFU implementation.
- Required for the MVP: simulcast, last-N / active-speaker video forwarding, top-N audio forwarding, promote-to-speaker, congestion control (TWCC, NACK/RTX, PLI), and SFU cascading across nodes.
- **coturn** provides TURN (including TLS on 443) with time-limited credentials.
- Recording is done by a hidden participant in `media-worker`, producing HLS stored in the tenant bucket.
- **Fallback:** if the Rust SFU is not production-ready at the Phase 2 gate, run self-hosted **LiveKit** behind the same signalling/token API for the pilot and continue the Rust SFU in parallel.
- An early spike (1 publisher → 30 subscribers) validates the approach; see [docs/spikes/0001-live-sfu.md](../spikes/0001-live-sfu.md).

## Alternatives considered

- **LiveKit only** — mature and fast to adopt, but not the in-house Rust engine the product requires; retained as fallback.
- **Mediasoup / Janus** — mature SFUs, but Node.js/C stacks outside our Rust expertise.
- **MCU (server-side mixing)** — CPU-heavy, higher latency and cost.
- **Peer-to-peer** — does not scale beyond a handful of participants.

## Consequences

- Full control over performance, features (proctoring, analytics) and cost.
- Highest technical risk in the project; needs load-testing bots and WebRTC statistics to keep quality visible.
- Keeping the signalling protocol independent makes the LiveKit swap contained if needed.
