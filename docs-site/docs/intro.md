---
sidebar_position: 1
title: Overview
slug: /intro
---

# Modern LMS documentation

Modern LMS is a multi-tenant Learning Management System for schools, colleges and universities: a Next.js web frontend, a Rust backend, PostgreSQL, S3-compatible storage, and an in-house live-class engine. One organisation ("tenant") can be anything from a single tutor to a university, each strictly isolated from every other.

This documentation is organised **by audience**, not just by topic — pick the section that matches what you're trying to do:

| If you are... | Go to |
|---|---|
| A student, teacher, school staff member, or guardian using the product | [User Guide](/users/intro) |
| An organisation admin, IT buyer, or anyone evaluating/running this for your institution | [Enterprise & Admin](/enterprise/intro) |
| Trying to understand how the whole system fits together | [Architecture](/architecture/intro) |
| Contributing to the Rust backend | [Backend](/backend/intro) |
| Contributing to the Next.js web frontend | [Frontend](/frontend/intro) |
| Looking for a specific HTTP endpoint | [API Reference](/api/intro) |
| Running, deploying, or self-hosting this platform | [Deployment & Operations](/deployment/intro) |

## What this product actually does

From the project's own README: organisation signup; role-based access control and organisation structure (campuses, departments, programs); timetabling and enrolment (with approval workflows); course content, including HLS-transcoded video; assignments, quizzes and exams; a full gradebook with configurable calculation formulas and grading scales; live classes (scheduled sessions, whiteboard, polls, breakout rooms, waiting room, co-hosts, staff/parent-teacher meetings); attendance (including QR check-in); chat; admissions; certificates and ID cards; finance (fee structures and invoicing); analytics; and a platform console for the people who run the service itself.

## Repository layout

```
backend/    Rust workspace — services (bins/) and shared crates (crates/), SQL migrations
web/        Next.js + TypeScript + MUI frontend — the only client
infra/      Docker (local dev stack, images)
docs/       Architecture Decision Records (ADRs)
docs-site/  This documentation site (Docusaurus)
```

## A note on verification status

Not every line of this codebase has been exercised the same way. Several external-provider integrations — Amazon SES, FCM/APNs push, AWS KMS, video transcoding via `ffmpeg` — are real, working client code gated behind optional configuration that has never been set in any environment this project has run in. Where that matters, the relevant page in [Backend](/backend/intro) or [Enterprise](/enterprise/intro) says so explicitly rather than implying something has been battle-tested that hasn't.
