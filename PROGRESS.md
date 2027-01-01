# Progress

Where Modern LMS stands today: what works, what is only partly done, and
what comes next. [PLAN.md](PLAN.md) describes where the project is going;
this file describes where it is.

**Last updated:** 2026-11-29

**Legend:** ✅ built and tested · 🟡 partly built, or built but not yet
checked against a real service · ⬜ not started

---

## At a glance

| Area | Status | Notes |
|---|:-:|---|
| Organisation signup and provisioning | ✅ | Email confirmation, own database and bucket per organisation |
| Roles, permissions and sign-in | ✅ | Two-factor sign-in, lockout after failed attempts, rate limits |
| Organisation structure | ✅ | Campuses, departments, programs, custom fields |
| People | ✅ | Staff and student accounts, CSV import, guardians |
| Admissions | ✅ | Public portal, applicant accounts, entrance tests, merit lists |
| Academics | ✅ | Courses, sections, timetable, enrolment approvals, promotion |
| Content and assessments | ✅ | Content, assignments, quizzes, exams, rubrics, gradebook |
| Live classes and meetings | ✅ | Video, screen share, whiteboard, polls, breakout rooms, code editor |
| Attendance and leave | ✅ | Including QR check-in |
| Communication | ✅ | Chat with moderation, announcements, LMS mail |
| Records | ✅ | Report cards, transcripts, certificates, ID cards, fees |
| Analytics | ✅ | Organisation analytics, at-risk flags |
| Platform console | ✅ | Organisations, suspend or reactivate, impersonation, audit log, migrations |
| Web app overview dashboards | 🟡 | The four home pages still show sample data |
| Notifications | ✅ | In-app notifications, preferences, and Web Push opt-in with service worker |
| Video | ✅ | FFmpeg shipped in workers image; HLS transcoding and live-class recording pipeline wired |
| Sending email from a school's own domain | ✅ | Shared cached sender lookup across all email paths and periodic DNS recheck in provisioner |
| Cloud integrations (Amazon SES, Firebase, Apple push) | 🟡 | Written and unit-tested, never run against real accounts |
| Browser end-to-end tests | ✅ | Playwright suite in `web/e2e/` covering all portals and live-class smoke tests |
| Production deployment (Kubernetes, Terraform) | ✅ | Helm chart (`infra/helm/modern-lms`) and AWS Terraform example (`infra/terraform/aws`) |

---

## Backend

Six services in `backend/bins/` share code from `backend/crates/`.

| Service | What it does | Status |
|---|---|:-:|
| `platform-api` | Signup, organisation registry, platform console, fake email for development | ✅ |
| `provisioner` | Creates, checks and suspends each organisation's database, role and bucket; re-checks custom domains | ✅ |
| `lms-api` | Everything inside an organisation | ✅ |
| `media-sfu` | Live-class video engine (WebRTC), with simulcast, speaker selection and multi-core rooms | ✅ |
| `workers` | Class and meeting reminders, migration checks, video transcoding | ✅ |
| `migrator` | Schema upgrades for the control database and every organisation's database, with a canary batch | ✅ |

**Tests:** about 400 tests across the workspace, including integration
tests that run against real Postgres, S3 storage and NATS in containers.
`cargo fmt`, `cargo clippy -D warnings` and `cargo test` pass.

## Web app

One Next.js app in `web/` serves every role.

| Portal | Status | Notes |
|---|:-:|---|
| Sign-in and organisation signup | ✅ | Includes the development fake-email option |
| Organisation admin console | ✅ | Every admin screen calls the real backend |
| Teacher portal | ✅ | Classes, gradebook, content, quizzes, check-in, live classes |
| Student portal | ✅ | Courses, grades, calendar, exams, quizzes, invoices, live classes |
| Guardian portal | ✅ | Children's attendance, grades, reports and fees |
| Platform console | ✅ | Organisations, migrations, impersonation, support notes |
| Admission portal and applicant accounts | ✅ | |
| Live-class meeting room | ✅ | Tested in a browser with a host and a student |
| Overview dashboards | ✅ | Live figures wired across organisation, staff, student, and platform overviews |
| Platform settings page | ✅ | Manage platform admin and support staff accounts |
| Staying signed in after a page reload | ✅ | Restored from httpOnly refresh cookies across all portals |

**Tests:** about 250 unit and component tests (Vitest). Lint, type checks
and the production build pass.

## Infrastructure

| Item | Status |
|---|:-:|
| Docker images for every service and the web app | ✅ |
| One-command local stack (`docker compose up -d --build`) | ✅ |
| Automatic schema migration and code-runner setup on start-up | ✅ |
| Kubernetes, Helm and Terraform for production | ⬜ |
| Hosted CI | Not planned. Contributors run the checks locally. |

---

## Known gaps

These are known and open. None of them is hidden in the code.

- **No real external service has been used yet.** Amazon SES (school email
  domains), Firebase and Apple push, and key management are written and
  unit-tested, but never run against real accounts.
- **Page reloads sign you out** on most pages, because the access token is
  kept in memory only.
- **No browser end-to-end test suite.**
- **Live classes have no recording.**

## Next up

The open work is written up as build guides in [nextup/](nextup/README.md).
Each guide says what to build, where it fits, how to test it, and when it
is done.

| # | Work | Size |
|:-:|---|:-:|
| 01 | Browser push notifications | M |
| 02 | Stay signed in across page reloads | S |
| 03 | Finish sending email from a school's own domain | M |
| 04 | Live-class recording and video transcoding | L |
| 05 | Make the live-class engine more robust at scale | L |
| 06 | Browser end-to-end tests and device testing | M |
| 07 | More languages for report cards and transcripts | S–M |
| 08 | Check the cloud integrations against real accounts | S |
| 09 | An in-house S3 client | M |
| 10 | In-house JWT signing | M |
| 11 | Redis pub/sub instead of NATS | M |
| 12 | Smaller dependency clean-ups | S each |

Also open, without a guide yet:

- Replace the sample data on the overview dashboards with real figures.
- Production deployment files (Kubernetes manifests or Helm charts).

<sub>Sizes: **S** is about a day, **M** a few days, **L** a week or more.</sub>
