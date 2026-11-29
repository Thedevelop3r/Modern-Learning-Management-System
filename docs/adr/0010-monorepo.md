# 0010. Single monorepo

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §4

## Context

The system spans a Rust backend, a web app, infrastructure code and documentation. API changes frequently touch both backend and client.

## Decision

Keep everything in one repository:

```
backend/    Rust workspace (services, shared crates, migrations)
web/        Next.js web app
infra/      Docker images and the Compose stack
docs/       Development guide, ADRs, spikes
docs-site/  Documentation website
nextup/     Build guides for open work
scripts/    Demo data and end-to-end checks
```

## Alternatives considered

- **Polyrepo (one repo per service/app)** — independent release cycles, but cross-cutting API changes need coordinated PRs and version juggling.

## Consequences

- Atomic changes across API, client and infrastructure; one place to search.
- Contributors run the checks for the parts they changed (see CONTRIBUTING.md).
- Clear ownership via `CODEOWNERS` as the number of maintainers grows.
