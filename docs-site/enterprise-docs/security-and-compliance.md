---
sidebar_position: 5
title: Security & compliance
---

# Security & compliance

This page distinguishes clearly between what's **built and working today**, and what's a **documented design target** the platform is working toward — both matter in a procurement conversation, but they're not the same thing, and this page says which is which rather than blurring them.

## Isolation

Every organisation has its own database and its own storage bucket — never a shared database with row filtering. See [Architecture → Multi-tenancy model](/architecture/multi-tenancy) for why this was chosen specifically to make "export everything for this institution" or "delete everything for this institution" a straightforward, low-risk operation rather than a query someone has to get exactly right across a shared schema.

## Account security

- **Two-factor authentication** is mandatory for any account holding organisation-settings, role-assignment, or user-management permissions, on any non-local deployment — not optional, not a checkbox an admin forgets to tick.
- Login attempts are rate-limited and a specific login name locks out after five failed attempts within a deployment-configured window, with escalating lockout duration on repeated failures.
- A **separate login and token system** exists for platform staff versus your organisation's own users — platform staff credentials and tokens can never be used to access a tenant's data as if they were a tenant user's own session, and vice versa.

## Audit logging

Two separate logs, intentionally never merged into one:

- **Your organisation's own audit log** (`GET /v1/audit-log`) — visible to your own admins, including entries for when platform staff impersonate one of your users (see [Platform console](./platform-console)).
- **The platform's own internal audit log** — visible only to platform staff, recording every console action taken about any organisation, including yours.

## Encryption

- Secrets that must be stored server-side (notably, your organisation's own database credentials) are sealed with authenticated encryption under a platform-wide key that's never stored in any database.
- Your storage bucket can be encrypted with a key specific to your organisation (depends on the platform operator having AWS KMS configured) — ask your platform operator whether this applies to your specific deployment if dedicated-key encryption is a contractual requirement for you.

## What is, and isn't, true today

Be direct with procurement/security teams about this distinction:

**Built and enforced today:**
- Database-and-bucket-per-tenant isolation.
- Mandatory 2FA for admin-capable accounts outside local development.
- Separate credential/token namespaces for platform staff vs. tenant users.
- Dual audit logging (tenant-side and platform-side), written transactionally with the actions they record.
- Secrets-at-rest sealing for stored credentials.
- Config-level hardening that refuses to let a deployment start with development-grade secrets outside local development.

**Designed and planned, not yet independently verified or certified:**
- **SOC 2 Type II / ISO 27001** certification — stated as a target ahead of university/enterprise sales, not yet attained. Ask the platform operator for current status if this is a contractual requirement.
- A formal **annual external penetration test** before general availability and after major releases — a stated practice, not something this documentation can independently confirm has happened for any specific deployment.
- **Field-level encryption** for especially sensitive fields (national ID numbers, medical/counsellor notes) — planned, not yet implemented; today these fields are protected by the same per-tenant database isolation as everything else, not an additional per-field encryption layer.
- **Cross-provider backup replication and quarterly restore drills**, and a 5-minute recovery-point objective — the stated design target; verify current backup posture and tested recovery times directly with your platform operator rather than assuming them from this document.
- **In-country data residency** beyond the platform's current hosting region — the architecture supports adding regions without a redesign (each tenant records a region from day one), but check with your platform operator which regions, if any, are actually live for your contract.

## Compliance framework posture

The platform's documented baseline is **GDPR**, treated as the strictest common denominator, layered with jurisdiction-specific requirements where relevant: FERPA and COPPA in the United States, UK GDPR, data protection laws in the UAE, Saudi Arabia, Pakistan, India and Brazil among others. Organisations in jurisdictions whose data-residency requirements the platform's current hosting region can't meet are declined at signup rather than silently accepted and under-served. A Data Processing Agreement, with your institution as data controller and the platform as processor, is the intended mechanism for formalising this relationship — request one from your platform operator as part of onboarding if your institution requires it.

If a specific certification, audit report, or compliance attestation is a hard requirement for your procurement process, ask the platform operator directly for its current status rather than relying on this documentation, which describes the system's design, not a point-in-time compliance snapshot.
