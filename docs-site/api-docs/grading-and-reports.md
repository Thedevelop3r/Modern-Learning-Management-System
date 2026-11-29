---
sidebar_position: 4
title: Grading & reports
---

# Grading & reports

## Grade scales & categories (`grading.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/grade-scales` | Grade scales, with their bands |
| POST | `/v1/grade-scales` | Created |
| PUT | `/v1/grade-scales/{id}` | Updated (bands replaced wholesale) |
| DELETE | `/v1/grade-scales/{id}` | Deleted |
| GET | `/v1/grade-scale-assignments` | Department/program/term overrides |
| PUT | `/v1/grade-scale-assignments` | Set |
| DELETE | `/v1/grade-scale-assignments/{scope_type}/{scope_id}` | Cleared (falls back to the default scale) |
| GET | `/v1/sections/{id}/categories` | Assessment categories |
| POST | `/v1/sections/{id}/categories` | Created |
| PATCH | `/v1/categories/{id}` | Updated |
| DELETE | `/v1/categories/{id}` | Deleted (its assignments/quizzes become uncategorised) |
| GET | `/v1/sections/{id}/gradebook/weighted` | Weighted gradebook with grade bands |

## Calculation formulas & GPA (`calculation.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/calculation-formulas` | Calculation formulas |
| POST | `/v1/calculation-formulas` | Created |
| PUT | `/v1/calculation-formulas/{id}` | Updated |
| DELETE | `/v1/calculation-formulas/{id}` | Deleted |
| POST | `/v1/calculation-formulas/preview` | The formula's result against sample data |
| GET | `/v1/calculation-formula-assignments` | Department/program overrides |
| PUT | `/v1/calculation-formula-assignments` | Set |
| DELETE | `/v1/calculation-formula-assignments/{scope_type}/{scope_id}` | Cleared (falls back to the default formula) |
| POST | `/v1/sections/{id}/publish-results` | Published |
| GET | `/v1/sections/{id}/results` | Published results, by student name |
| GET | `/v1/me/gpa` | Term GPA and cumulative GPA |
| GET | `/v1/students/{id}/gpa` | Term GPA and cumulative GPA |
| GET | `/v1/guardian/students/{id}/gpa` | Term GPA and cumulative GPA |

## Results workflow & grade-change requests (`results_workflow.rs`, `grade_change_requests.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/sections/{id}/results/status` | The section's current result-submission state |
| POST | `/v1/sections/{id}/results/submit` | Submitted for review |
| POST | `/v1/sections/{id}/results/approve` | Approved |
| POST | `/v1/sections/{id}/results/return` | Returned for fixes |
| POST | `/v1/sections/{id}/results/publish` | Published |
| GET | `/v1/course-results/{id}/grade-change-requests` | Requests for this result, newest first |
| POST | `/v1/course-results/{id}/grade-change-requests` | Requested |
| POST | `/v1/grade-change-requests/{id}/approve` | Approved and applied |
| POST | `/v1/grade-change-requests/{id}/reject` | Rejected |

Results move through a deliberate submit → approve/return → publish workflow rather than being visible to students the moment a teacher enters them — this gives a department head or academic office a review step before grades go live.

## Report cards, transcripts & certificates (`report_cards.rs`, `certificates.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/me/report-card/{term_id}` | Report card PDF |
| GET | `/v1/students/{id}/report-card/{term_id}` | Report card PDF |
| GET | `/v1/me/transcript` | Transcript PDF |
| GET | `/v1/students/{id}/transcript` | Transcript PDF |
| GET | `/v1/guardian/students/{id}/report-card/{term_id}` | Report card PDF |
| GET | `/v1/guardian/students/{id}/transcript` | Transcript PDF |
| GET | `/v1/verify/{token}` | The document is genuine (public — printed on the PDF as a QR code) |

See [Communication & library](./communication-and-library) for the certificate-template endpoints (certificates and ID cards share the same template engine).

## Analytics & at-risk signals (`analytics.rs`, `at_risk.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/analytics/summary` | Organisation-wide dashboard metrics |
| GET | `/v1/analytics/by-campus` | Per-campus dashboard metrics, plus one row for anything not tied to a campus |
| GET | `/v1/sections/{id}/at-risk-students` | Every enrolled student with their at-risk signals |
