# Plan

Where Modern LMS is going, and why it is built the way it is. For what is
already done, see [PROGRESS.md](PROGRESS.md). For the reasoning behind
individual technical choices, see the decision records in
[docs/adr](docs/adr/README.md).

**Last updated:** 2026-11-29

**Contents**

1. [Vision](#1-vision)
2. [Principles](#2-principles)
3. [Who it is for](#3-who-it-is-for)
4. [Architecture](#4-architecture)
5. [Multi-tenancy](#5-multi-tenancy)
6. [Feature scope](#6-feature-scope)
7. [Live classes](#7-live-classes)
8. [Security and privacy](#8-security-and-privacy)
9. [Roadmap](#9-roadmap)
10. [Decisions](#10-decisions)
11. [Open questions](#11-open-questions)
12. [Risks](#12-risks)

---

## 1. Vision

A complete, free and open-source learning management system for schools,
colleges and universities. An institution signs up, gets its own isolated
workspace, sets up its structure (campuses, departments, programs, staff
and classes), and runs its whole academic life from one web app:
admissions, courses, timetables, live and recorded classes, assignments,
exams, grading, attendance, communication and reports.

## 2. Principles

| Principle | What it means in practice |
|---|---|
| **Free for everyone** | No paid plans, quotas, billing or locked features. Every organisation gets everything. |
| **Strict isolation** | Each organisation's data lives in its own database and its own storage bucket. No query can reach another organisation's data. |
| **One client** | One responsive web app serves every role, on desktop and phone browsers. |
| **Self-hostable** | Built only on open standards and open-source components: PostgreSQL, the S3 API, Redis, NATS and Docker. Anyone can run it. |
| **Secure by default** | Encrypted in transit and at rest, audited admin actions, development secrets refused outside local development. |
| **Fast on modest hardware** | Rust backend, small web bundles, heavy screens loaded only when used. |
| **Few dependencies** | Small in-house code is preferred over a large dependency for a small job. |

## 3. Who it is for

| Role | What they do in Modern LMS |
|---|---|
| **Organisation owner and admins** | Set up the institution, manage people, admissions, academics, finance and reports |
| **Teachers and staff** | Teach classes, run live sessions, grade, take attendance, communicate |
| **Students** | Follow courses, join live classes, take quizzes and exams, see grades and fees |
| **Guardians** | Follow their children's attendance, grades, reports and fees |
| **Applicants** | Apply through the public admission portal and follow their application |
| **Platform operators** | Run the platform itself: organisations, migrations, support |

## 4. Architecture

```
  Browser ──▶ web (Next.js) ──┬──▶ platform-api   signup, organisation registry, platform console
     │                        └──▶ lms-api        everything inside an organisation
     └── WebRTC ──▶ media-sfu                     live classes

  provisioner   creates and checks each organisation's database and bucket
  workers       background jobs: reminders, migration checks, video transcoding
  migrator      schema upgrades, canary batch first

  Shared: PostgreSQL (control database + one database per organisation),
  S3-compatible storage (one bucket per organisation), NATS JetStream,
  Valkey/Redis, coturn, Piston (sandboxed code runner)
```

| Layer | Choice | Why |
|---|---|---|
| Backend | Rust with Axum, SQLx and Tokio | Fast, memory-safe, and a mature ecosystem for web services |
| Frontend | Next.js 15, React, TypeScript, MUI | One app for every role, with server rendering for sign-in and public pages |
| Database | PostgreSQL 17, PgBouncer | Reliable, and a database per organisation stays manageable behind a pooler |
| Storage | Any S3-compatible service (RustFS locally) | Portable across providers |
| Messaging | NATS JetStream | Events between services and durable job queues, with a small footprint |
| Cache and rate limits | Valkey (Redis) | Shared rate limits across replicas |
| Live media | Own Rust SFU built on `str0m`, plus coturn | Full control over a core feature |
| API contract | OpenAPI, generated from the code | Served at `/openapi.json`, with interactive docs at `/docs` |
| Packaging | Docker images and Docker Compose | One command to run everything |

The backend is one Rust workspace that builds six separate services from
shared crates. That keeps development simple while each service can still
scale on its own.

## 5. Multi-tenancy

- **Control database** (one, global): the organisation registry, platform
  staff, signup and confirmation, custom domains, provisioning state. It
  holds no student data.
- **Organisation database** (one per organisation): everything about that
  institution. It has no reference to any other organisation.
- **Storage bucket** (one per organisation).

How a request finds its organisation:

1. Each organisation has a subdomain (`{slug}.your-domain`) and can add its
   own domains, verified through DNS.
2. `lms-api` resolves the organisation from the request's host name and
   loads its connection details from the registry (cached, and refreshed
   immediately over NATS when an organisation changes).
3. Every access token names its organisation. A token used against a
   different organisation is rejected.

Provisioning runs right after the administrator confirms their email: the
provisioner creates the database and role, runs migrations, seeds defaults,
and creates the bucket. Every step is idempotent, so a retry is always
safe.

Schema changes are always backward compatible (expand, migrate, contract),
so old and new versions of the services can run side by side while the
migrator upgrades organisations in batches, canary batch first.

## 6. Feature scope

**Built** means it is in the code today; see [PROGRESS.md](PROGRESS.md) for
details. **Planned** means it is in scope but not built yet.

| Area | Built | Planned |
|---|---|---|
| Onboarding | Signup, email confirmation, setup of structure | Guided setup wizard; import from other LMSs |
| Organisation | Campuses, departments, academic years, custom fields, custom domains, audit log | Mailbox provisioning into Google Workspace or Microsoft 365 |
| People | Staff and student accounts from username and email templates, CSV import, guardians | Single sign-on (Google, Microsoft, SAML), passkeys |
| Admissions | Public portal, applicant accounts, entrance tests, merit lists, emails | Document checks and offer letters |
| Academics | Programs, courses, sections, timetable, enrolment approvals, promotion | Automatic timetable generation |
| Content | Modules, lessons, files, video upload with HLS streaming | Recording of live classes, captions |
| Assessments | Assignments, quizzes, exams, rubrics, question banks | Webcam proctoring (see below), plagiarism checks |
| Grading | Configurable scales, weights and formulas, report cards, transcripts, grade change requests | More report-card languages |
| Attendance | Manual, QR check-in, from live classes, leave requests, staff attendance | — |
| Communication | Chat, moderation, announcements, LMS mail, in-app notifications | Browser push notifications |
| Finance | Fee structures and invoices (a school's own bookkeeping) | Online fee payment |
| Other | Library, certificates and ID cards, analytics, at-risk flags | Transport, hostel and HR modules |
| Platform | Organisation management, impersonation with audit, migrations dashboard | Platform settings page |

**Webcam proctoring (planned).** Exam monitoring would run detection on the
student's own device, upload only short evidence clips to the
organisation's bucket, and leave every decision to a human invigilator.
It needs per-exam consent, an in-person alternative for students who
decline, short retention, and guardian consent for minors.

**Out of scope for now:** payroll, procurement and inventory; a public
course marketplace across organisations; native mobile or desktop apps.

## 7. Live classes

The live-class engine is the project's own Selective Forwarding Unit (SFU),
written in Rust. An SFU forwards each participant's media to the others
without decoding it, which scales far better than mixing video on the
server and far better than peer-to-peer.

- Simulcast: each camera sends several quality layers, and each viewer gets
  the layer that suits them.
- Only the loudest few audio tracks and the most relevant videos are
  forwarded per room.
- Large rooms spread across CPU cores.
- coturn relays media for networks that block direct connections.
- The web app adds screen share, a shared whiteboard (with maths and code),
  polls, breakout rooms, a waiting room, co-hosts and a shared code editor.

Target: up to 500 interactive participants in one class. The design and
its measurements are in [docs/spikes/0001-live-sfu.md](docs/spikes/0001-live-sfu.md).

## 8. Security and privacy

- Passwords hashed with Argon2; optional two-factor sign-in, which is
  required for administrators outside local development.
- Rate limits per client and a growing lockout after failed sign-ins.
- Short-lived access tokens kept in memory; refresh tokens only in
  HTTP-only cookies.
- Every permission is checked on the server. Hiding a button in the web
  app is never the only protection.
- Admin and platform actions are written to audit logs. Platform staff
  impersonating a user appears in the organisation's own audit log too.
- Accounts for minors are created by the school and linked to a guardian.
- The services refuse to start outside local development with any
  development secret still in place.
- Baseline for privacy: GDPR, plus local rules where an organisation
  operates.

## 9. Roadmap

### Done

- **Foundations:** monorepo, Rust workspace, web app, Docker stack, live
  engine prototype, decision records.
- **Organisations and administration:** signup, provisioning, roles,
  structure, staff and student accounts, admissions, platform console,
  custom domains.
- **Teaching and learning:** courses, content, live classes, assessments,
  gradebook, attendance, communication, guardian portal, finance,
  analytics.

### Now: ready for contributors

- Replace sample data on the portal overview dashboards with real figures.
- Keep users signed in across page reloads.
- Browser end-to-end tests.
- Browser push notifications.
- Check the cloud integrations (Amazon SES, Firebase, Apple push) against
  real accounts.

Each item with a build guide is listed in [nextup/](nextup/README.md).

### Next

- Live-class recording and a production-ready video pipeline.
- Live engine robustness at scale.
- Single sign-on and passkeys.
- Deployment files for production (Kubernetes manifests or Helm charts).
- More languages, including right-to-left layouts, for the app and for
  report cards.

### Later

- Webcam proctoring for online exams.
- Mailbox provisioning into Google Workspace and Microsoft 365.
- Integrations when people ask for them: LTI 1.3, SCORM and xAPI, webhooks,
  public API keys.
- Optional modules: transport, hostel, HR, online fee payment.

## 10. Decisions

| Topic | Decision |
|---|---|
| Price | Free for everyone. No plans, quotas or billing. |
| License | MIT |
| Isolation | A database and a bucket for every organisation; shared application services |
| Client | One Next.js web app for every role ([ADR 0011](docs/adr/0011-nextjs-web-client.md)) |
| Backend | Rust and Axum ([ADR 0002](docs/adr/0002-rust-axum-backend.md)) |
| Messaging | NATS JetStream ([ADR 0005](docs/adr/0005-nats-jetstream-messaging.md)) |
| Live engine | Own Rust SFU ([ADR 0006](docs/adr/0006-rust-sfu-with-livekit-fallback.md)) |
| Repository | One monorepo ([ADR 0010](docs/adr/0010-monorepo.md)) |
| Signup | Instant access after email confirmation, no manual review |
| Grading | Fully configurable scales, weights and formulas, locked per term once results are published |
| Minors | Accounts created by the school only, linked to a guardian |
| Languages | English first; Arabic and Urdu (right-to-left) and organisation-defined translations planned |
| CI | No hosted CI. Contributors and reviewers run the checks locally. |

## 11. Open questions

1. **Production deployment format.** Kubernetes manifests, Helm charts, or
   a hardened Compose file for small installations? Contributions and
   opinions are welcome.
2. **Redis or NATS for events.** Both run today. Moving events to Redis
   would remove one dependency ([nextup/11](nextup/11-redis-instead-of-nats.md)).
3. **Hosted email.** Running our own mail server (for example Stalwart) is
   an idea only. It needs real demand first.

## 12. Risks

| Risk | Mitigation |
|---|---|
| The custom live engine has quality problems at scale | Load-testing bot, simulcast and speaker selection; LiveKit remains a documented fallback |
| Running many organisation databases (migrations, connections, backups) | PgBouncer, a migrator with a canary batch, backward-compatible migrations |
| Data leaking between organisations | A database per organisation, tokens bound to one organisation, isolation tests |
| Children's data privacy | Guardian links, data minimisation, school-created accounts only |
| Abuse of free self-service signup | Email confirmation, signup rate limits; more controls as needed |
| School networks blocking video traffic | TURN relay over TCP and TLS |
| Wrong results from configurable grading formulas | A sandboxed expression language, previews, formulas locked per term, tests |
| Too few maintainers | Clear build guides in `nextup/`, small focused pull requests, documented patterns |
