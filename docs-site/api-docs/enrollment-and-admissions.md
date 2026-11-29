---
sidebar_position: 5
title: Enrolment & admissions
---

# Enrolment & admissions

## Enrolments (`enrollments.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/sections/{id}/enrollments` | Enrolments |
| POST | `/v1/sections/{id}/enrollments` | Enrolled |
| POST | `/v1/sections/{id}/enrollments/import` | Per-row results; `committed` says whether the enrolments were saved |
| DELETE | `/v1/sections/{id}/enrollments/{student_id}` | Dropped (the record is kept, marked dropped) |
| POST | `/v1/sections/{id}/enrollments/{student_id}/complete` | Marked completed |
| GET | `/v1/students/{id}/enrollments` | Enrolments |
| GET | `/v1/me/enrollments` | Enrolments |
| GET | `/v1/me/enrollment-requests` | Requests |
| POST | `/v1/me/enrollment-requests` | Created |
| GET | `/v1/enrollment-requests` | Requests |
| POST | `/v1/enrollment-requests/{id}/approve` | Approved and applied |
| POST | `/v1/enrollment-requests/{id}/reject` | Rejected |

Every enrolment path — direct enrolment, CSV import, and admissions acceptance — runs the same prerequisite check (has the student completed the course named as this section's prerequisite?).

## Admissions (`admissions.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/public/programs` | Programs (public — no auth, for the admissions site) |
| POST | `/v1/public/applications` | Submitted (public) |
| POST | `/v1/public/applications/{id}/documents` | Upload URL (public) |
| GET | `/v1/applications` | Applications |
| GET | `/v1/applications/{id}` | Application |
| GET | `/v1/applications/{id}/documents/{document_id}/download` | Download URL |
| PATCH | `/v1/applications/{id}/status` | Updated |
| PUT | `/v1/applications/{id}/entrance-test` | Scheduled |
| PUT | `/v1/applications/{id}/entrance-test/score` | Recorded |
| GET | `/v1/applications/merit-list` | Ranked applicants |
| GET | `/v1/applications/funnel` | Admissions funnel |
| GET | `/v1/applications/funnel/by-program` | Per-program admissions funnel |
| POST | `/v1/applications/{id}/accept` | Accepted |

Accepting an application (`POST /v1/applications/{id}/accept`) is what actually creates the student account — it reuses the same account-ID-template machinery as `POST /v1/students`.
