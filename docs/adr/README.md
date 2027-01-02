# Architecture Decision Records

Each ADR captures one significant decision, its context and consequences. ADRs are immutable once accepted; to change a decision, write a new ADR that supersedes the old one and update the status of the old one.

Use [`template.md`](template.md) for new records. Number sequentially. Numbers 0004 and 0009 were withdrawn and are not reused.

| # | Title | Status |
|---|---|---|
| [0001](0001-record-architecture-decisions.md) | Record architecture decisions | Accepted |
| [0002](0002-rust-axum-backend.md) | Rust + Axum for backend services | Accepted |
| [0003](0003-tiered-database-per-tenant.md) | A database and bucket per tenant | Accepted |
| [0005](0005-nats-jetstream-messaging.md) | NATS JetStream for events and jobs | Superseded by [0012](0012-redis-pubsub-for-tenancy-events.md) |
| [0006](0006-rust-sfu-with-livekit-fallback.md) | Own Rust SFU for live classes, LiveKit as fallback | Accepted |
| [0007](0007-custom-domains-cloudflare-for-saas.md) | Custom domains via Cloudflare for SaaS | Accepted |
| [0008](0008-organisation-email-provisioning.md) | Organisation email via Google Workspace / Microsoft 365 provisioning | Accepted |
| [0010](0010-monorepo.md) | Single monorepo | Accepted |
| [0011](0011-nextjs-web-client.md) | Next.js web app as the only client | Accepted |
| [0012](0012-redis-pubsub-for-tenancy-events.md) | Redis / Valkey pub/sub for tenancy events | Accepted |
| [0013](0013-standalone-organization-mode.md) | Standalone single-organisation mode | Accepted |
