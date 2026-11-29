---
sidebar_position: 8
title: Observability
---

# Observability

## Logging

Every service calls `mlms_telemetry::init(service_name, json_logs)` at startup. `json_logs` is true for every `MLMS_ENVIRONMENT` except `local`, so production logs are structured JSON (ready for a log aggregator), while local development gets human-readable output. Log verbosity is controlled by `MLMS_LOG` — a `tracing`/`RUST_LOG`-style filter, e.g. `MLMS_LOG=debug,sqlx=warn`, default `info`.

**There is no OpenTelemetry trace export yet** — the telemetry crate's own doc comment flags this as a stated future addition. Today, observability is logs plus the health/metrics endpoints below, not distributed tracing.

## Health checks

Every HTTP service (`lms-api`, `platform-api`, `media-sfu`) exposes:

```
GET /health/live     # liveness — always {"status": "ok"} once the process is up
GET /health/ready     # readiness — pings the control-database pool, 503 if unreachable
```

Wire these to your orchestrator's liveness/readiness probes directly — `/health/ready` is specifically designed to flip to "not ready" (rather than crash the process) if the control database is briefly unavailable at startup or during a database failover.

## Metrics

**Only `media-sfu` exposes a Prometheus `/metrics` endpoint** — on the same port as its WebSocket signalling, so restrict that specific path at your ingress rather than firewalling the whole port. See [Scaling the SFU](./scaling-the-sfu#what-to-watch) for which metrics matter and why.

`lms-api` and `platform-api` do **not** expose Prometheus metrics today. If you need request-rate/latency dashboards for them, you'll need to add a metrics exporter or derive numbers from structured logs — there isn't a built-in endpoint for it yet.

## What to alert on, practically

Given the above, a reasonable starting alerting set for a self-hosted deployment:

- `/health/ready` failing on `lms-api` or `platform-api` for more than a minute or two — almost always a control-database connectivity problem.
- `media-sfu`'s `mlms_sfu_udp_send_errors_total` or `mlms_sfu_lagging_disconnects_total` climbing — a shard running out of headroom; see [Scaling the SFU](./scaling-the-sfu).
- The `migrator tenants` command's own exit code and summary line — a non-zero exit means at least one non-canary tenant failed to migrate and needs investigation (a canary failure already stopped the rollout before this point).
- Provisioning jobs stuck in `provisioning`/`failed` status for longer than expected — visible in the [platform console](/enterprise/platform-console)'s organisation detail view, which shows the 10 most recent provisioning attempts and their errors.
