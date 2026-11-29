# 0001. Record architecture decisions

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §10

## Context

Modern LMS is a large, long-lived open-source system. Many foundational choices (language, tenancy model, real-time engine) are expensive to reverse, and new contributors need to understand *why* they were made, not just *what* was built.

## Decision

We record every significant architectural decision as a short Markdown ADR in `docs/adr/`, using `template.md`. An ADR is required when a decision:

- introduces or replaces a language, framework, datastore or managed service;
- changes tenant isolation, security boundaries or data residency;
- changes a public API contract or cross-service protocol;
- is costly to reverse.

ADRs are reviewed in pull requests like code. Accepted ADRs are not edited except to update their status; a changed decision gets a new ADR that supersedes the old one.

## Alternatives considered

- **Wiki pages** — drift away from the code and are not reviewed with it.
- **Only PLAN.md** — good for the big picture, but becomes hard to track how individual decisions evolved.

## Consequences

- Decisions are discoverable next to the code and versioned in git.
- Small overhead per significant change.
