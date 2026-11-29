<div align="center">

# 11 · Redis pub/sub instead of NATS

![area](https://img.shields.io/badge/area-crates%2Ftenancy%20%2B%20infra-6366F1) ![size](https://img.shields.io/badge/size-M-F59E0B) ![win](https://img.shields.io/badge/win-one%20less%20service-22C55E)

</div>

## Why

NATS does one job here: telling every replica that an organisation's status
or a custom domain changed, so it drops its cache immediately rather than
waiting for the cache's time-to-live. Redis (Valkey) is already in the stack
and does pub/sub. Moving the job over removes a whole service from Compose
and Kubernetes, `async-nats` (15 crates), and the last source of `rand 0.8`
and `thiserror 1`.

## What exists today

| Piece | Where |
|---|---|
| Publisher and subscriber | `backend/crates/tenancy/src/events.rs`: `publish_status_changed`, `publish_domain_changed`, `subscribe_status_changes` |
| Subjects | two, matched with one wildcard subscription |
| Who publishes | platform-api (suspend, reactivate, domain changes) and the provisioner |
| Who subscribes | lms-api, which invalidates `TenantRegistry`'s caches (`crates/tenancy/src/registry.rs`) |
| Tests that prove it | `bins/lms-api/tests/it/tenant_cache_invalidation.rs` and `domain_cache_invalidation.rs` |
| Settings | `nats.url` (`MLMS_NATS__URL`); Redis is `redis.url` |
| Infra | the `nats` service in `infra/docker/compose.yaml`, plus the test harness's shared NATS container |

## Plan

1. **Pick a client.** Check `Cargo.lock` for a Redis client already in the
   build. If there isn't one, compare `redis` (with `tokio-comp`) against
   `fred` on crate count, and pick the smaller. RESP is simple enough that a
   ~150-line client for `PUBLISH` and `SUBSCRIBE` is also reasonable, if the
   crate counts disappoint.
2. **Keep the API.** Rewrite `events.rs` behind the same three functions.
   Map the two subjects to channels (`tenancy.status`, `tenancy.domain`), and
   the wildcard subscription to `SUBSCRIBE` on both, or `PSUBSCRIBE tenancy.*`.
3. **Reconnect.** A pub/sub connection that drops loses messages published
   meanwhile. On reconnect, the subscriber must **clear the whole tenant
   cache once**, so nothing stale survives a gap. Log the reconnect.
4. **Remove NATS:**
   - the `nats` service and volume from `compose.yaml`, and `MLMS_NATS__URL` from the app services
   - `NatsSettings` from `crates/config`
   - the NATS container from the test harness (`bins/lms-api/tests/it/common/mod.rs`), with a Valkey one in its place
   - `async-nats` from the `Cargo.toml` files
   - mentions in `env.md`, the README, `docs-site/deployment-docs/local-dev-stack.md`, and ADR 0005. Write a new ADR that supersedes 0005; don't edit it.

## Tests

- [ ] The two cache-invalidation integration tests pass unchanged, against Valkey
- [ ] New integration test: kill and restart the subscriber's connection, then publish; the change is seen (thanks to the clear-on-reconnect)
- [ ] The full suite still runs in about the same time (the harness starts Valkey instead of NATS)

## Done when

- [ ] `async-nats` is gone from `Cargo.lock`, and `nats` from `compose.yaml`
- [ ] A new ADR supersedes 0005
- [ ] fmt, clippy and the full test suite pass, and the Compose stack starts without NATS
