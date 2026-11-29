---
sidebar_position: 9
title: Admission portal & mail
---

# Admission portal & mail

## Admission portal settings (`portal.rs`)

An organisation's public admission page: its content, the application
form's questions and portal announcements. The public read needs no auth;
the rest need the admissions-management permission.

| Method | Path | Description |
|---|---|---|
| GET | `/v1/public/admission-portal` | The organisation's public admission portal page (no auth) |
| GET | `/v1/admission-portal` | The portal's settings, for editing |
| PUT | `/v1/admission-portal` | Saves the portal's settings and content |
| GET | `/v1/admission-form-fields` | The application form's questions, in display order |
| POST | `/v1/admission-form-fields` | Adds a question |
| PATCH | `/v1/admission-form-fields/{id}` | Edits a question (its type stays as created) |
| DELETE | `/v1/admission-form-fields/{id}` | Removes a question; answers already given keep their copy |
| GET | `/v1/portal-announcements` | Every portal announcement, newest first |
| POST | `/v1/portal-announcements` | Posts an announcement on the public portal |
| DELETE | `/v1/portal-announcements/{id}` | Takes an announcement off the portal |

## Applicant accounts (`applicants.rs`)

Applicants are not organisation members. They have their own accounts and
sessions, separate from staff and students, and the web app keeps their
session in its own cookie (`/apply`).

| Method | Path | Description |
|---|---|---|
| POST | `/v1/applicant/signup` | Creates an applicant account and emails a verification code |
| POST | `/v1/applicant/verify` | Confirms the email address with the code, and signs in |
| POST | `/v1/applicant/resend-code` | Sends a new code. Always 202, so it never reveals which emails have accounts; at most once a minute and five times per code |
| POST | `/v1/applicant/login` | Signs an applicant in |
| POST | `/v1/applicant/forgot-password` | Emails a password reset code. Always 202 |
| POST | `/v1/applicant/reset-password` | Sets a new password with the reset code. Ends every session, and counts as verifying the email address |
| GET | `/v1/applicant/me` | The signed-in applicant |
| GET | `/v1/applicant/applications` | The applicant's own applications, newest first |
| POST | `/v1/applicant/applications` | Applies to a program. The portal must be open, and an applicant can't have two live applications to the same program |
| GET | `/v1/applicant/applications/{id}` | One of the applicant's own applications |
| POST | `/v1/applicant/applications/{id}/withdraw` | Withdraws an application that is still waiting for a decision |
| POST | `/v1/applicant/applications/{id}/documents` | A presigned upload URL for a document, while the application is still waiting for a decision |

Staff review applications through [Enrolment & admissions](./enrollment-and-admissions).

## Admission email templates (`admission_mail.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/mail-templates` | Every automatic admission email, as currently worded |
| PUT | `/v1/mail-templates/{kind}` | Rewords one automatic email |
| DELETE | `/v1/mail-templates/{kind}` | Goes back to the built-in wording |

## LMS mail (`mail.rs`)

Every member can have a mailbox at `{local}@{slug}.mail.{platform_domain}`,
plus shared ones such as `admissions@`. Mail is stored in the organisation's
own database and never leaves the platform (crate `mlms-lmsmail`).

| Method | Path | Description |
|---|---|---|
| GET | `/v1/mail/mailboxes` | The member's mailboxes: their own first (created on first use), then shared ones they may use |
| GET | `/v1/mail/unread-count` | Unread messages across every mailbox the member may use, for a badge |
| GET | `/v1/mail/directory` | Addresses for "To" suggestions: members who have opened Mail, and shared mailboxes. At most 20 |
| GET | `/v1/mail/mailboxes/{id}/messages` | One folder of a mailbox, newest first |
| POST | `/v1/mail/mailboxes/{id}/messages` | Sends a message from a mailbox, or saves it as a draft |
| DELETE | `/v1/mail/mailboxes/{id}/trash` | Empties a mailbox's trash for good |
| GET | `/v1/mail/messages/{id}` | Opens a message, marking it read |
| PATCH | `/v1/mail/messages/{id}` | Marks read or unread, stars, or moves to or from the trash |
| DELETE | `/v1/mail/messages/{id}` | Deletes a message (or discards a draft) for good |

## Development fake inboxes (platform-api, `fake_mail.rs`)

For development and demos only: someone signing up can ask for a made-up
address instead of a real one. Mail to `@{fake_mail.domain}` is stored, never
sent. The config refuses to turn this on in production.

| Method | Path | Description |
|---|---|---|
| GET | `/v1/fake-mail/status` | Whether fake email is available. The one route that answers even when it's off |
| POST | `/v1/fake-mail/mailboxes` | Creates a fake inbox with a generated address and password (the password is shown only in this response) |
| POST | `/v1/fake-mail/auth/login` | Signs in to a fake inbox |
| GET | `/v1/fake-mail/me` | The signed-in inbox and its unread count |
| GET | `/v1/fake-mail/messages` | Lists a folder, newest first |
| POST | `/v1/fake-mail/messages` | Sends or replies. Each recipient's outcome is in `deliveries` |
| GET | `/v1/fake-mail/messages/{id}` | Opens a message, marking it read |
| PATCH | `/v1/fake-mail/messages/{id}` | Marks read or unread, or moves to or from the trash |
| DELETE | `/v1/fake-mail/messages/{id}` | Deletes a message for good |
| DELETE | `/v1/fake-mail/trash` | Empties the trash for good |
