---
sidebar_position: 1
title: API reference overview
slug: /intro
---

# API reference

There are two separate HTTP APIs:

- **`lms-api`** (port 8080 locally) — the tenant-facing API. Every path below without a `/platform` prefix lives here, mounted on whichever host resolves to a tenant (`{slug}.modernlms.app`, or a verified custom domain).
- **`platform-api`** (port 8081 locally) — the control plane: signup, the tenant registry, and the platform staff console. Paths are either public (`/v1/public/*`, `/v1/signup*`) or under `/v1/platform/*`.

Both expose a live, generated OpenAPI document and interactive docs:

```
GET /openapi.json   # machine-readable spec
GET /docs            # interactive Swagger-style UI
```

The pages in this section are a **hand-curated, domain-organised reference** built from the route handlers' own documentation — useful for browsing and linking to from other docs. For a fully generated, always-current reference (every request/response schema, every status code), point an OpenAPI tool at a running service's `/openapi.json` — see [Generating the full OpenAPI reference](#generating-the-full-openapi-reference) below.

## Conventions across every endpoint

- **Auth**: a `Bearer` access token in `Authorization`, obtained from `POST /v1/auth/login` (tenant users) or `POST /v1/platform/auth/login` (platform staff). These are two entirely separate token namespaces — see [Backend → Auth & RBAC](/backend/auth-and-rbac). A handful of routes are genuinely public and need no token: `/v1/public/*`, `/v1/signup*`, `/v1/auth/login`, `/v1/auth/login/two-factor`, `/v1/auth/refresh`, `/v1/verify/*`, `/v1/calendar-feed/{token}`, `/v1/lesson-playback/{token}/*`.
- **Errors** are [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) problem details (`application/problem+json`), with meaningful status codes. See [Errors](#errors) below.
- **Pagination**, where it applies, is keyset-based (`before`/`after` a cursor), not offset-based — audit logs and similar "newest first" lists use this.
- **Tenant scoping** is implicit: which organisation a request hits is determined entirely by the `Host` header, never by a path parameter or request body field.

## Errors

### The error body

Both APIs return errors as [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) problem details, with `Content-Type: application/problem+json`. Handlers build them from `ApiError` in `backend/crates/http-common/src/error.rs`.

```json
{
  "type": "about:blank",
  "title": "Unprocessable Entity",
  "status": 422,
  "detail": "No such campus"
}
```

| Field | Meaning |
|---|---|
| `type` | Always `about:blank` today, so the status code is the error type. |
| `title` | The standard reason phrase for the status code, such as `Not Found`. It is the same for every error with that status. |
| `status` | The HTTP status code, repeated in the body. |
| `detail` | A short sentence a person can read, safe to show in the UI. Missing on `401` and `500` (see below). |

There is no machine-readable error code per problem yet. Branch on `status`, and show `detail` to the user. Don't parse `detail`: its wording can change.

### Status codes

| Status | When you get it | What a client should do |
|---|---|---|
| `400 Bad Request` | The request itself is malformed, for example a missing `Host` header, or a CSV file that can't be read. | Fix the request. Retrying unchanged won't help. |
| `401 Unauthorized` | No access token, or the token is invalid or expired. Comes with `WWW-Authenticate: Bearer` and **no** `detail`, so it never says why a token was rejected. | Get a new access token from `POST /v1/auth/refresh` and retry once. If the refresh also returns `401`, send the user to sign in. |
| `403 Forbidden` | Signed in, but not allowed to do this: a missing permission, an applicant whose email isn't verified, or a suspended organisation. | Don't retry. Show `detail`. Refreshing the token won't change the answer. |
| `404 Not Found` | The record doesn't exist **or** you aren't allowed to know it exists. Also returned when no organisation is served at the request's host. | Treat it as missing. |
| `409 Conflict` | The change clashes with existing data, for example a duplicate email or ID, or an action that doesn't fit the record's current state. | Show `detail` and let the user change their input. Reload the record if it may have changed. |
| `422 Unprocessable Entity` | The request is well-formed but a value is invalid, for example a reference to a campus that doesn't exist, or a field that fails validation. Most validation errors in the API use this code. | Show `detail` next to the form. The message usually names the field. |
| `429 Too Many Requests` | Rate limit reached, or sign-in locked after repeated failed attempts. Comes with a `Retry-After` header giving the wait in seconds. | Wait at least `Retry-After` seconds before trying again. Don't retry in a loop: each further failed sign-in makes the lockout longer. |
| `500 Internal Server Error` | A bug or unexpected failure. Details go to the server log, never to the client, so there is no `detail`. | Show a generic message. It's safe to retry a read; for a write, check whether it happened first. |
| `503 Service Unavailable` | A dependency is down, for example the organisation's workspace is still being set up or is unavailable, or the code-runner for the live-class editor can't be reached. | Retry later, with backoff. |

### Errors that are not problem details

Some requests are rejected by the web framework (axum) before a handler runs. These responses have a **plain-text** body, not JSON:

| Status | Cause |
|---|---|
| `400` | The JSON body has a syntax error, or a path or query parameter has the wrong type. |
| `413` | The request body is larger than the allowed size. |
| `415` | A JSON body was sent without `Content-Type: application/json`. |
| `422` | The JSON is valid, but doesn't match the expected shape (a missing field or a wrong type). |

Clients should check the `Content-Type` of an error response before parsing it as JSON, and fall back to the status code and raw text.

### Errors from the web app's own routes

The Next.js app forwards some calls to the backend through its own route handlers under `web/src/app/api/`. When the backend can't be reached at all, these return `502` with a small JSON body such as `{"detail": "The backend is unreachable."}`. Otherwise they pass the backend's status and body through unchanged.

## Generating the full OpenAPI reference

To browse the complete, schema-accurate reference for whichever version of the backend you're running:

```sh
# with the dev stack and lms-api running locally
curl -s http://hps.modernlms.localhost:8080/openapi.json -o lms-api.openapi.json
curl -s http://localhost:8081/openapi.json -o platform-api.openapi.json
```

Either open `http://localhost:8080/docs` / `http://localhost:8081/docs` directly in a browser for the interactive Swagger UI, or feed the JSON files into a static-site OpenAPI renderer (e.g. [`docusaurus-plugin-openapi-docs`](https://github.com/PaloAltoNetworks/docusaurus-openapi-docs) or [Redocly](https://redocly.com/)) to generate a fully detailed, always-in-sync reference site alongside these hand-written pages.

## Sections

- [Accounts & people](./accounts-and-people) — auth, sessions, 2FA, staff, students, roles, custom fields, account ID templates, organisation profile.
- [Academics & content](./academics-and-content) — courses, programs, calendar, timetable, lesson content & HLS video, coursework, quizzes, rubrics, exams.
- [Grading & reports](./grading-and-reports) — grade scales, calculation formulas, results workflow, report cards/transcripts, analytics, at-risk signals.
- [Enrolment & admissions](./enrollment-and-admissions) — enrolments, enrolment requests, public admissions, bulk import.
- [Attendance & leave](./attendance-and-leave) — section/staff attendance, QR check-in, leave requests.
- [Live classes & meetings](./live-classes-and-meetings) — rooms, scheduled sessions, breakout rooms, polls, whiteboard, the integrated IDE, staff/parent-teacher meetings.
- [Communication & library](./communication-and-library) — chat, announcements, notifications, push devices, lesson notes/bookmarks, library, finance, certificates/ID cards.
- [Admission portal & mail](./admission-portal-and-mail) — the public admission portal, applicant accounts, admission email templates, LMS mail, development fake inboxes.
- [Domains & admin](./domains-and-admin) — custom domains, sending-domain email, audit log.
- [Platform API](./platform-api) — signup, the tenant registry, platform staff console.
