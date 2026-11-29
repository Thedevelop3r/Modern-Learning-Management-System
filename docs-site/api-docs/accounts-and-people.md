---
sidebar_position: 2
title: Accounts & people
---

# Accounts & people

## Auth (`auth.rs`, `sessions.rs`, `two_factor.rs`)

| Method | Path | Description |
|---|---|---|
| POST | `/v1/auth/login` | Signed in, or a challenge to complete with `POST /v1/auth/login/two-factor` |
| POST | `/v1/auth/login/two-factor` | Signed in |
| POST | `/v1/auth/change-password` | Password changed |
| GET | `/v1/me` | Current user |
| POST | `/v1/auth/refresh` | New tokens; the presented refresh token no longer works |
| POST | `/v1/auth/logout` | Signed out; the session's tokens no longer work |
| GET | `/v1/me/sessions` | Live sessions |
| DELETE | `/v1/me/sessions/{id}` | Signed out |
| GET | `/v1/me/two-factor` | Two-factor authentication status for the current user |
| POST | `/v1/me/two-factor/setup` | Add this to the app, then confirm with a code |
| POST | `/v1/me/two-factor/confirm` | On; keep the recovery codes somewhere safe |
| POST | `/v1/me/two-factor/recovery-codes` | New recovery codes |
| DELETE | `/v1/me/two-factor` | Off |
| DELETE | `/v1/users/{id}/two-factor` | Off; the user signs in with their password and sets it up again |

See [Backend → Auth & RBAC](/backend/auth-and-rbac) for the full login/2FA/session model.

## Staff (`staff.rs`, `staff_import.rs`, `staff_attendance.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/staff` | Staff |
| POST | `/v1/staff` | Created |
| GET | `/v1/staff/{id}` | Staff member |
| PATCH | `/v1/staff/{id}` | Updated |
| POST | `/v1/users/{id}/status` | Status set |
| POST | `/v1/users/{id}/reset-password` | New temporary password |
| POST | `/v1/staff/import` | Per-row results; `committed` says whether the accounts were saved |
| GET | `/v1/staff/import/{id}` | The import's persisted report (temporary passwords never re-shown) |

## Students & guardians (`students.rs`, `student_import.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/students` | Students |
| POST | `/v1/students` | Admitted |
| GET | `/v1/students/{id}` | Student with guardians |
| PATCH | `/v1/students/{id}` | Updated |
| POST | `/v1/students/{id}/guardians` | Linked |
| DELETE | `/v1/students/{id}/guardians/{guardian_id}` | Unlinked |
| GET | `/v1/guardians` | Matching guardians (at most 20) |
| GET | `/v1/me/students` | The guardian's own students (empty for other accounts) |
| POST | `/v1/students/import` | Per-row results; `committed` says whether the students were admitted |
| GET | `/v1/students/import/{id}` | The import's persisted report |

## Roles & permissions (`roles.rs`, `assignments.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/permissions` | Permission catalogue |
| GET | `/v1/roles` | System roles first, then custom roles |
| POST | `/v1/roles` | Custom role created |
| PATCH | `/v1/roles/{key}` | Updated; the key stays the same |
| DELETE | `/v1/roles/{key}` | Deleted |
| GET | `/v1/users/{id}/roles` | Role assignments |
| POST | `/v1/users/{id}/roles` | Assigned |
| DELETE | `/v1/users/{id}/roles/{assignment_id}` | Removed |

## Custom fields (`custom_fields.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/custom-fields` | Definitions, in display order |
| POST | `/v1/custom-fields` | Created |
| PATCH | `/v1/custom-fields/{id}` | Updated |
| DELETE | `/v1/custom-fields/{id}` | Deleted, along with every subject's value for it |
| GET | `/v1/staff/{id}/custom-fields` | Every staff custom field, with this member's own value |
| PUT | `/v1/staff/{id}/custom-fields` | Replaced |
| GET | `/v1/students/{id}/custom-fields` | Every student custom field, with this student's own value |
| PUT | `/v1/students/{id}/custom-fields` | Replaced |

## Account ID templates (`templates.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/account-templates` | Templates per kind of account |
| PUT | `/v1/account-templates/{subject}` | Saved; existing accounts keep their IDs |
| POST | `/v1/account-templates/{subject}/preview` | Generated values |

See [Backend → Crates](/backend/crates) (`idtemplate`) for the template syntax, e.g. `{ORG}-{DEPT}-{YYYY}-{SEQ:4}`.

## Organisation structure & profile (`structure.rs`, `organization.rs`, `public.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/campuses` | Campuses |
| POST | `/v1/campuses` | Created |
| PATCH | `/v1/campuses/{id}` | Updated |
| DELETE | `/v1/campuses/{id}` | Deleted |
| GET | `/v1/departments` | Departments |
| POST | `/v1/departments` | Created |
| PATCH | `/v1/departments/{id}` | Updated |
| DELETE | `/v1/departments/{id}` | Deleted |
| GET | `/v1/organization` | The organisation |
| PATCH | `/v1/organization` | Updated |
| POST | `/v1/organization/logo` | Upload URL |
| DELETE | `/v1/organization/logo` | Removed |
| GET | `/v1/public/tenant-config` | Organisation configuration (public — no auth; used to render branding before sign-in) |
