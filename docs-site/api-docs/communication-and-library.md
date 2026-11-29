---
sidebar_position: 8
title: Communication & library
---

# Communication & library

## Chat (`chat.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/me/conversations` | Conversations, most recently active first |
| POST | `/v1/me/conversations` | The direct conversation (new or already existing) |
| GET | `/v1/conversations/{id}/messages` | Up to 200 most recent messages, oldest first |
| POST | `/v1/conversations/{id}/messages` | Sent |
| PUT | `/v1/conversations/{id}/read` | Marked read |
| GET | `/v1/conversations/{id}/participants` | Participants |
| POST | `/v1/conversations/{id}/participants` | Added |
| DELETE | `/v1/conversations/{id}/participants/{user_id}` | Removed |
| POST | `/v1/messages/{id}/report` | Reported |
| GET | `/v1/message-reports` | Reports, newest first |
| POST | `/v1/message-reports/{id}/resolve` | Resolved |

## Announcements & notifications (`announcements.rs`, `notifications.rs`, `push.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/announcements` | Visible announcements |
| POST | `/v1/announcements` | Posted |
| DELETE | `/v1/announcements/{id}` | Deleted |
| POST | `/v1/announcements/{id}/read` | Marked read |
| GET | `/v1/announcements/postable-scopes` | Scopes the caller can post an announcement to |
| GET | `/v1/guardian/students/{id}/announcements` | Visible announcements |
| GET | `/v1/me/notifications` | Recent notifications, newest first |
| POST | `/v1/me/notifications/{id}/read` | Marked read |
| GET | `/v1/me/notification-preferences` | Every notification kind, with its current email/push setting |
| PUT | `/v1/me/notification-preferences/{kind}` | Updated |
| POST | `/v1/me/devices` | Registered (`platform` is `ios`/`android`/`web`) |
| DELETE | `/v1/me/devices/{token}` | Unregistered |

The in-app channel can never be turned off per notification kind; email and push are each independently opt-outable. See [Backend → Crates](/backend/crates) (`notify`, `push`) for delivery mechanics.

## Lesson notes & bookmarks (`notes.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/lessons/{id}/notes` | The signed-in user's own notes on this lesson |
| POST | `/v1/lessons/{id}/notes` | Created |
| PATCH | `/v1/notes/{id}` | Updated |
| DELETE | `/v1/notes/{id}` | Deleted |
| PUT | `/v1/lessons/{id}/bookmark` | Bookmarked (already bookmarked is a no-op) |
| DELETE | `/v1/lessons/{id}/bookmark` | Unbookmarked (not bookmarked is a no-op) |
| GET | `/v1/me/bookmarks` | Every lesson the signed-in user has bookmarked, newest first |

## Library (`library.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/library/items` | Catalogue, by title |
| POST | `/v1/library/items` | Created |
| PATCH | `/v1/library/items/{id}` | Updated |
| DELETE | `/v1/library/items/{id}` | Deleted, along with its loan history |
| POST | `/v1/library/items/{id}/issue` | Issued |
| POST | `/v1/library/loans/{id}/return` | Returned |
| GET | `/v1/library/loans` | Loans, most recently issued first |
| GET | `/v1/me/library/loans` | The caller's own loans |

## Finance (`finance.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/fee-structures` | Fee structures |
| POST | `/v1/fee-structures` | Created |
| PATCH | `/v1/fee-structures/{id}` | Updated |
| DELETE | `/v1/fee-structures/{id}` | Deleted — invoices already generated from it are kept, just detached |
| POST | `/v1/invoices` | Created (ad-hoc, not from a fee structure) |
| POST | `/v1/fee-structures/{id}/generate-invoices` | Invoices created this run (already-billed students are skipped) |
| GET | `/v1/invoices` | Invoices |
| POST | `/v1/invoices/{id}/mark-paid` | Marked paid |
| POST | `/v1/invoices/{id}/waive` | Waived — no longer owed, not counted as paid |
| GET | `/v1/finance/defaulters` | Defaulters, highest overdue total first |
| GET | `/v1/me/invoices` | The signed-in student's invoices |
| GET | `/v1/guardian/students/{id}/invoices` | The student's invoices |

This is tuition/fee invoicing for the institution itself. Modern LMS itself is free, so there is no platform billing.

## Certificates & ID cards (`certificates.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/certificate-templates` | Templates |
| POST | `/v1/certificate-templates` | Created |
| PUT | `/v1/certificate-templates/{id}` | Updated |
| DELETE | `/v1/certificate-templates/{id}` | Deleted; already-issued certificates keep their rendered text |
| POST | `/v1/students/{id}/certificates` | Issued |
| GET | `/v1/students/{id}/certificates` | Issued certificates, newest first |
| GET | `/v1/me/certificates` | The signed-in student's own issued certificates, newest first |
| GET | `/v1/students/{id}/certificates/{certificate_id}/pdf` | Certificate PDF |
| GET | `/v1/me/certificates/{certificate_id}/pdf` | Certificate PDF |
| GET | `/v1/verify/certificates/{token}` | The document is genuine (public) |

ID cards and offer letters reuse the same template engine as a different template `kind`, rather than a parallel system.

## Dashboard (`dashboard.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/me/dashboard` | Dashboard summary |

## Calendar feed (`calendar_feed.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/me/calendar` | Calendar events, earliest first |
| POST | `/v1/me/calendar-feed-token` | The feed URL, with a fresh secret token |
| GET | `/v1/calendar-feed/{token}` | An iCalendar (`.ics`) feed (public — token-authenticated, for subscribing from an external calendar app) |
