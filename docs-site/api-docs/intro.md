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
- **Errors** follow [RFC 7807](https://www.rfc-editor.org/rfc/rfc7807) `application/problem+json`: `{"status": 404, "title": "...", "detail": "human-readable reason"}`. HTTP status codes are used meaningfully — `401` (no/invalid token), `403` (authenticated but not permitted), `404`, `409` (conflict, e.g. a duplicate), `422` (validation failure).
- **Pagination**, where it applies, is keyset-based (`before`/`after` a cursor), not offset-based — audit logs and similar "newest first" lists use this.
- **Tenant scoping** is implicit: which organisation a request hits is determined entirely by the `Host` header, never by a path parameter or request body field.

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
