# 0008. Organisation email via Google Workspace / Microsoft 365 provisioning

- **Status:** Accepted
- **Date:** 2026-09-14
- **Plan reference:** PLAN.md §6

## Context

Institutions want addresses on their own domain for students and staff (e.g. `xyzstudent@hps.edu.pk`), and the LMS must send notifications that appear to come from the school. Running mail servers at scale (deliverability, spam, abuse, IP reputation) is an operational business in itself.

## Decision

- **Transactional email** (password resets, notifications) is sent through **Amazon SES** using per-tenant verified domain identities (DKIM, SPF, DMARC); unverified tenants send from a platform domain.
- **Mailboxes** are provisioned into the institution's **Google Workspace** (Admin SDK Directory API) or **Microsoft 365** (Microsoft Graph) when accounts are generated, using the institution's address templates, and suspended/removed following the account lifecycle.
- Self-hosted mailboxes using **Stalwart Mail Server** (Rust, multi-tenant, JMAP) remain a possible later addition, subject to real demand.

## Alternatives considered

- **Host mail ourselves from launch** — full integration, but heavy deliverability and abuse operations too early.
- **Transactional only** — does not meet the mailbox requirement.

## Consequences

- World-class deliverability and mail features without mail operations.
- Institutions need (often free/discounted) education subscriptions with Google or Microsoft.
- We maintain two provider integrations and handle their API quotas and error cases.
