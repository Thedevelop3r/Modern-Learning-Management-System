---
sidebar_position: 4
title: Security & data
---

# Security & data

This page covers how security and data protection are actually built; for what that means in a contract/compliance conversation, see [Enterprise → Security & compliance](/enterprise/security-and-compliance).

## Secrets at rest

Sensitive values that must be stored (most notably, each tenant's generated database password) are **sealed**, not stored in the clear, via `mlms_secrets`: XChaCha20-Poly1305 AEAD, a fresh random nonce every time something is sealed, under a 32-byte key that lives only in process configuration/a secret manager — never in the database itself. See [Backend → Crates](/backend/crates) (`secrets`).

## Encryption at rest for tenant storage

Each tenant's object storage bucket can have its **own AWS KMS encryption key**, provisioned automatically when an organisation is created (if KMS credentials are configured for the deployment) — a minimal, hand-written KMS REST client (`DescribeKey`/`CreateKey`/`CreateAlias`) under `alias/mlms-tenant-{tenant uuid}`, then `PutBucketEncryption` sets that key as the bucket's default. Without KMS configured, buckets keep the storage backend's own default encryption. This is the mechanism behind PLAN.md's Enterprise-tier "optional customer-managed key" promise — today it provisions one platform-managed key per tenant, not yet a true customer-supplied key.

## Transport & token security

- Every token (tenant access, tenant refresh, platform-staff access/refresh, live-room token) uses a **distinct signing secret**, and [config validation](/backend/multi-tenancy-and-config#config-validation) actively refuses to start if any two of them are equal or too short outside local development.
- A tenant access token's `tid` claim is checked against the tenant resolved from the request's `Host` header on every request — a token can never be replayed against a different organisation even if its signature verifies.
- Login uses a constant-time comparison even for unknown accounts (`verify_password_or_dummy`), so a timing side-channel can't be used to enumerate valid email addresses.
- Admin-capable accounts (anyone holding `org.settings.manage`, `role.assign`, or `user.manage`) are required to enrol in two-factor authentication outside local development — see [Backend → Auth & RBAC](/backend/auth-and-rbac#two-factor-authentication).

## Audit logging

Two separate audit logs exist, intentionally never merged:

- A **tenant-side** log (`audit_log`, inside each organisation's own database) — visible to that organisation's own admins, recording things like domain changes and, notably, **when platform staff impersonate one of their users**.
- A **platform-side** log (`platform_audit_log`, in the control database) — visible only through the platform console, recording every staff action: suspend/reactivate, impersonation, support notes.

Both are written inside the same database transaction as the action they record, so an audit entry can never exist without the change actually having happened (or vice versa).

## Rate limiting and lockout

Login, token refresh, signup, and admissions-application submission are all rate-limited per client IP, shared across every replica when Redis/Valkey is reachable (falling back to independent per-process limits if it's briefly unreachable — a client can transiently exceed the configured limit across N replicas in that case, but requests don't start failing outright). A login *name* separately locks out for a minute after five failed attempts, doubling on each further failure up to 15 minutes — this lockout is stored in the tenant database itself, so unlike the IP limiter it's never affected by Redis availability.

## Compliance posture (as designed)

PLAN.md's security & compliance section sets **GDPR as the global baseline** — the strictest common denominator — layered with region-specific requirements: FERPA & COPPA (US), UK GDPR, UAE/KSA PDPL, Pakistan's PECA/PDP bill, India's DPDP Act, Brazil's LGPD. Countries whose in-country storage laws the current EU hosting region can't meet (for example, Russia) are **blocked at signup** rather than silently under-served. Webcam proctoring is treated as high-risk biometric-adjacent processing, requiring explicit consent and retention limits. A Data Processing Agreement is intended with each institution, with the institution as data controller and the platform as processor. SOC 2 Type II / ISO 27001 are planned for later, ahead of university/enterprise sales motions requiring them.

**Honest status**: this is the documented design target, not an attained certification — see [Enterprise → Security & compliance](/enterprise/security-and-compliance#what-is-and-isnt-true-today) for what's actually implemented versus planned.

## Backups & disaster recovery (as designed)

The plan calls for continuous Postgres WAL archiving to object storage with an RPO of 5 minutes or less and 30-day retention, per-tenant logical restore capability, object storage versioning, and cross-provider backup replication (the primary region is Hetzner; backups replicate to a second provider). A target RTO of 1 hour for an Enterprise-tier region-wide incident, 4 hours for Plus. Quarterly restore drills are planned to keep this true rather than aspirational.
