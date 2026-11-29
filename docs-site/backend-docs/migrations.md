---
sidebar_position: 6
title: Migrations
---

# Migrations

## Two migration sets

```
backend/migrations/control/   16 files   # the control database
backend/migrations/tenant/    56 files   # applied identically to every tenant database
```

Both use timestamp-prefixed filenames (`YYYYMMDDHHMMSS_description.sql`) and are **embedded at compile time** into the service binaries via `sqlx::migrate!` (`mlms_db::CONTROL_MIGRATOR`, `TENANT_MIGRATOR`) — no filesystem access to `backend/migrations` is needed at runtime; migrations ship inside the compiled binary.

Tenant migrations must be **backward compatible** — written as "expand → migrate → contract" — because old and new application code may run against the same tenant schema simultaneously during a staged rollout across many independently-migrated tenant databases (see below).

## Applying migrations

```sh
cargo run --bin migrator -- control            # the control database, once
cargo run --bin migrator -- tenants            # every active/suspended tenant database
```

## The canary-then-batch rollout (`migrator tenants`)

Running `migrator tenants` against dozens, hundreds, or thousands of independent tenant databases is inherently risky — a migration that's subtly wrong for one tenant's particular data shape shouldn't take down the whole fleet, but it also shouldn't be silently skipped. The strategy:

1. Query every tenant with `organizations.status IN ('active', 'suspended')`, ordered by `tenant_resources.created_at` — **oldest tenants first**, a deterministic rollout order.
2. Split the list into a **canary group** (`--canary N`, default 5) and the remainder, chunked into **batches** (`--batch-size N`, default 50; `0` is treated as `1` so the rollout never stalls).
3. Migrate the canary group **one tenant at a time**. **If any canary tenant fails, the whole command aborts before touching any remaining batch.** This is the safety gate: a migration broken for some tenant's data is caught against only a handful of the oldest, most "battle-tested" tenants, not the entire fleet.
4. If the canary group passes cleanly (or `--canary 0` skips the gate entirely), the remaining batches migrate. Within and across batches, **one tenant's failure is logged and counted, but never stops the batch or the rollout** — only a canary failure is treated as stop-everything. Batches exist purely to produce periodic progress log lines, not for correctness.
5. At the end: a summary of total/failed/canary counts. The process exits with an error if any non-canary tenant failed (a canary failure has already aborted earlier).

```sh
cargo run --bin migrator -- tenants --canary 10 --batch-size 100
cargo run --bin migrator -- tenants --canary 0   # skip the canary gate entirely
```

## Writing a migration

1. Decide control vs. tenant — platform-wide state goes in `backend/migrations/control/`, anything specific to one school goes in `backend/migrations/tenant/`.
2. Name it `$(date -u +%Y%m%d%H%M%S)_short_description.sql`.
3. Write it to be safe mid-rollout across tenants: add columns with defaults or as nullable before backfilling, don't drop a column the still-running previous version of the code reads, prefer additive changes you clean up in a later migration once the rollout is complete.
4. If touching the tenant set, consider what a canary failure would look like — does the migration itself validate cleanly against an empty/minimal tenant as well as a long-lived one with years of data?
