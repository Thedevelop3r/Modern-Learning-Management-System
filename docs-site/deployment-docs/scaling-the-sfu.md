---
sidebar_position: 6
title: Scaling the SFU
---

# Scaling the SFU

`media-sfu` is the one service whose performance tuning matters most under load — see [Architecture → Live classes](/architecture/live-classes) for how it fits into the system first.

## Engine shards

```
MLMS_LIVE__SFU__ENGINE_THREADS   # default: one per CPU
MLMS_LIVE__SFU__UDP_BIND         # shard N binds UDP port 50000 + N
MLMS_LIVE__SFU__ANNOUNCE_IP      # the ICE candidate address the SFU announces
```

The SFU announces the machine's primary IP address as its ICE candidate by default — behind NAT or in a container, set `ANNOUNCE_IP` explicitly (e.g. a floating/public IP), or set `UDP_BIND` to control which interface it binds.

## Bandwidth-bounding knobs

```
MLMS_LIVE__SFU__TOP_N_AUDIO     # default: 3 loudest audio tracks forwarded per room
MLMS_LIVE__SFU__LAST_N_VIDEO    # default: 9 video tracks forwarded per room (hosts first, then recent speakers)
```

Set either to `0` to forward every participant's stream to every other participant — only reasonable for small rooms; it defeats the point of an SFU at any real room size.

## Room spilling across shards

```
MLMS_LIVE__SFU__ROOM_SPILL_AFTER   # default: 100
```

Once a room's home shard holds more than this many members, new viewers join the least-loaded shard instead, and the publisher's own shard relays media to them. This is the mechanism that lets one room scale past a single shard/CPU core's capacity — raise it only if you've confirmed a single shard comfortably handles more than 100 participants on your hardware; lower it if one shard is saturating before 100.

## Throughput knobs

```
MLMS_LIVE__SFU__SEND_BATCH          # packets per sendmmsg call, default 64
MLMS_LIVE__SFU__UDP_BUFFER_BYTES     # socket buffer size, default 4 MiB, capped by net.core.rmem_max
MLMS_LIVE__SFU__RTP_FORWARDING       # default true: forward RTP directly rather than depacketise/repacketise per subscriber
```

If you raise `UDP_BUFFER_BYTES` past your kernel's `net.core.rmem_max`, it's silently capped there — raise the kernel limit too if you need a bigger buffer.

## Load testing before you tune blind

```sh
cargo run --release --bin sfu-bot -- --subscribers 30 --seconds 20
```

Run this against a candidate configuration before changing defaults in production — see `docs/spikes/0001-live-sfu.md` in the repository for the original design and measurements these defaults came from.

## What to watch

`media-sfu` is the only service exposing Prometheus `/metrics` (same port as signalling — restrict that path at the ingress). Watch, per shard: room/participant/track gauges, `..._media_bytes_out_total`, `..._udp_send_errors_total`, `..._lagging_disconnects_total`, and `..._selection_drops_total`/`..._muted_drops_total` (participants whose media is being dropped because they're outside the top-N/last-N window — a rising rate here, with headroom elsewhere, is a signal to raise those limits rather than add shards).
