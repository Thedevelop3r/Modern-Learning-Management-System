---
sidebar_position: 3
title: Platform console
---

# The platform console

This is run by **platform staff** — the people who operate Modern LMS itself, not your organisation's own admins. It's worth understanding what they can see and do about your organisation, since it's part of the trust relationship, not something hidden.

## What platform staff can see

- Your organisation's status, region, allocated database and bucket (never a database password — that's sealed and never surfaced anywhere, including here), and custom domains with their verification status.
- Current resource usage: active student/staff counts, total storage, live sessions scheduled this month, and this month's observed live-class minutes. This view exists for support and planning; there are no usage limits to enforce.
- The 10 most recent provisioning attempts and their errors, if your organisation ever had trouble being set up.
- Internal support notes platform staff have added about your organisation — these are never shown to you, by design (they're for the support team's own context, not a customer-facing record).

## What platform staff can do

- **Suspend / reactivate** your organisation. A suspension takes effect essentially immediately across every API server — every active session for your users ends on their next request, not gradually. This is logged in the platform's own audit log and reaches you via your organisation's support relationship, not as an in-product notice.
- **Impersonate one of your users** — sign in as them, for support purposes, when they must be `active` and a reason is required. This is **never silent on your side**: it's recorded both in the platform's own audit log *and* in your organisation's own [audit log](./security-and-compliance#audit-logging), visible to your own admins, as `user.impersonated`. There is no separate in-the-moment consent prompt shown to the impersonated user — the audit trail is the accountability mechanism, not a pop-up asking permission first.

## What platform staff cannot do

- They cannot see your database password (sealed, never surfaced).
- Support-role staff (as opposed to admin-role staff) can only *read* the console — suspending an organisation, reactivating one, or impersonating a user all require the admin role specifically, and are refused outright for a support account.
- A newly invited staff account with a temporary password can't do anything at all until they change it — every endpoint except changing their own password and signing out refuses a temporary-password session.

## Checking what's happened to your organisation

Anything platform staff do that touches your organisation that *should* be visible to you shows up in your own tenant-side audit log (`GET /v1/audit-log`, available to anyone with the right permission in your organisation) — that's the authoritative record from your side, separate from whatever the platform's internal console shows its own staff.
