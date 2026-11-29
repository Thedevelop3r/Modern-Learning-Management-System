# 0005. NATS JetStream for events and jobs

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §4

## Context

Services need to exchange domain events (enrolled, submitted, session ended…), run durable background jobs (emails, imports, transcoding, provisioning) and fan out real-time messages across replicas. The infrastructure must stay small and cheap to operate.

## Decision

- Use **NATS with JetStream** as the event bus and durable work-queue system, via the `async-nats` client.
- Domain events are written to a **transactional outbox** table in the same database transaction as the change, then relayed to NATS — no lost or phantom events.
- Subjects are namespaced per tenant and domain, e.g. `tenant.<tenant_id>.courses.enrollment.created`.

## Alternatives considered

- **Kafka** — excellent for very high-volume streams, but heavy to operate at our scale.
- **RabbitMQ** — solid queues, weaker fit for streams/replay and a larger footprint.
- **Redis Streams** — fewer moving parts, but weaker durability guarantees and tooling for work queues.
- **Postgres-backed job queue (e.g. apalis)** — simplest start; acceptable for early prototypes but mixes job load with tenant databases.

## Consequences

- One lightweight component covers pub/sub, streams and work queues.
- Requires an outbox relay and idempotent consumers.
- Contributors must learn JetStream stream and consumer configuration.
