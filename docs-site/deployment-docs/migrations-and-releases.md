---
sidebar_position: 7
title: Migrations & releases
---

# Migrations & releases

The project has no hosted CI. Before every change is merged, contributors
and reviewers run the same checks locally; the list is in the repository's
`CONTRIBUTING.md`, "Checks to run".

## Rolling out a schema change safely

See [Backend → Migrations](/backend/migrations) for the full mechanics. The operational summary:

```sh
cargo run --bin migrator -- control                           # control DB, once
cargo run --bin migrator -- tenants                            # canary (5 oldest tenants) then batches of 50
cargo run --bin migrator -- tenants --canary 10 --batch-size 100  # tune for your fleet size
cargo run --bin migrator -- tenants --canary 0                 # skip the canary gate (use with real confidence)
```

If a canary tenant fails, the whole rollout stops before touching anything else — that's the point. Diagnose and fix (or roll back the migration) before re-running; don't reach for `--canary 0` to push past a failure you haven't understood.

Write every tenant migration as **backward compatible** ("expand → migrate → contract") — old and new application code may run against the same tenant schema simultaneously while a large fleet migrates in batches.

## Deploying a new backend version

The repo doesn't yet ship Helm/Terraform/Argo CD manifests (per the root README, these are planned to follow the Docker stack) — today, deploying means: build and push the three service images (`lms-api`, `platform-api`, `media-sfu`) from `backend.Dockerfile`, run `migrator control` then `migrator tenants` against the target database, and roll the application pods/containers. Because tenant migrations are backward-compatible by convention, you can migrate the database ahead of rolling the new application version, or vice versa, without a hard ordering requirement — but always test that assumption against your specific change before relying on it.
