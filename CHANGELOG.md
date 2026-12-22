# Changelog

All notable changes to Modern LMS are recorded here, newest first.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The project has not tagged numbered releases yet, so entries are grouped by
date. When you open a pull request with a user-visible change, add a line
under **Unreleased**.

## Unreleased

- Staff pages now have their own browser tab titles, Staff portal and Gradebook, instead of the same title on every page ([#42](https://github.com/Thedevelop3r/Modern-Learning-Management-System/issues/42)).
- The API reference now explains the error format, what each status code
  means and how clients should handle it ([#62](https://github.com/Thedevelop3r/Modern-Learning-Management-System/issues/62)).
- New troubleshooting page for the local Docker stack, in the deployment
  docs ([#60](https://github.com/Thedevelop3r/Modern-Learning-Management-System/issues/60)).

## 2026-11-29 — First public release

Modern LMS is now open source under the [MIT License](LICENSE) and open to
contributions.

### Added

- `LICENSE` (MIT), `CODE_OF_CONDUCT.md`, `SECURITY.md`, and contribution
  rules in `CONTRIBUTING.md`.
- `PROGRESS.md`: one place that lists what is built, what is partly built
  and what is next.
- `docs/development.md`: the full development guide, moved out of the
  README.
- A root `compose.yaml`, so `docker compose up -d --build` from the
  repository root starts the whole system.
- A one-shot `piston-setup` service that installs the live-class code
  editor's languages automatically.

### Changed

- The README is shorter: what the project is, screenshots, a quick start,
  and links to the detailed documents.
- `PLAN.md` is rewritten for a free, open-source project. The paid plans,
  billing design, team sizing and budget sections are gone.
- The web app now starts after the APIs it depends on.
- The documentation no longer links to a specific GitHub account.

### Fixed

- Signing in appeared to work but stayed on the sign-in page when the app
  was opened at any address other than `localhost`. Session cookies were
  marked `Secure` even over plain HTTP, so browsers dropped them. They are
  now `Secure` only when the request really arrived over HTTPS.

### Removed

- Hosted CI workflows. Contributors run the checks locally (see
  `CONTRIBUTING.md`).
- Outdated documents: the original brief, the old frontend migration log,
  and the superseded Flutter and hosting decision records.

## 2026-11-27 — The whole system starts with one command

### Changed

- `docker compose up -d --build` now starts every dependency, every backend
  service and the web app together. Previously the backend and web app sat
  behind an opt-in Compose profile, so a plain `up` started only the
  databases and other dependencies.
- The default platform console sign-in (`mlmsadmin` / `mlmspassword`) is
  shown in the README's quick start.

## 2026-11-16 — Everything is free; lighter dependencies; faster tests

### Removed

- Billing, plans, quotas, add-ons and feature flags. Every organisation gets
  every feature with no limits. A new migration drops the billing tables;
  older migrations stay so existing databases still upgrade.
- The web app's billing and plan pages.

School fee management (fee structures and student invoices) stays. It is a
school's own bookkeeping, not platform billing.

### Changed

- The backend test suite runs in about 75 seconds instead of many minutes.
  The `lms-api` integration tests build as one binary and share one set of
  database, storage and messaging containers.
- Several backend dependencies were replaced with small in-house code
  (argument parsing, rate limiting, an expiring cache, the API docs page).
- The web app's bundle is smaller: CSS animations replace an animation
  library, and the code editor no longer bundles languages it doesn't use.

## 2026-11-16 — Live classes tested in the browser

The live meeting room was tested end to end with a host and an enrolled
student: camera tiles, screen share, the shared whiteboard, and the code
editor running C, C++, Python and Java.

### Fixed

- A participant who joined late could see a black video tile when the
  presenter's camera was sending only lower-quality layers.
- The live-class page failed to load on the server because the code editor
  was loaded too early.
- Opening a live-class link directly could spin on "Joining…" forever,
  because nothing restored the session after a page load.
- A host without a working camera or microphone got no message, and screen
  sharing silently did nothing.
- The code editor's language install command didn't work.

## 2026-10-24 — Full test run; three fixes

### Fixed

- The end-to-end script and the README's signup example were missing
  fields that signup now requires.
- An analytics test depended on a fixed date and started failing a month
  later. It now uses a date relative to the database clock.
- Database migrations could be refused after switching between a Windows
  and a Linux checkout, because line endings changed the files' checksums.
  `.gitattributes` now keeps `.sql` and `.sh` files on LF everywhere.

## 2026-10-23 — A real meeting room for live classes

### Added

- A full video meeting room: video tiles, microphone and camera controls,
  a participants panel with host moderation, and raise hand.
- Screen sharing.
- A richer whiteboard with pens, shapes, text, LaTeX maths and code
  snippets.
- A shared code editor: the host writes and runs C, C++, Python or Java,
  and everyone else watches. Code runs in a separate sandbox (Piston), never
  inside the backend.

## 2026-10-22 — Guardian portal and more live-class tools

### Added

- A guardian portal: a parent sees their own children's attendance, grades,
  report cards, transcripts, announcements and fees.
- Live-class polls and breakout rooms in the web app.
- Chat moderation, and adding or removing members of a group chat.
- `env.md`, listing every setting the backend, Compose stack and web app
  read.

### Removed

- The Flutter app. The Next.js web app is now the only client.

## 2026-10-21 — The Next.js web app

### Added

- The Next.js web app, covering every role: the platform console, the
  organisation admin console, the student portal, the teacher portal, group
  and one-to-one chat, and a public admissions form.
- Dockerfiles and Compose services for running the backend and web app in
  containers.

## Before 2026-10-21

The backend services were built first: organisation signup and
provisioning, a database and storage bucket per organisation, roles and
permissions, academics, content, assessments, grading, attendance, chat,
admissions, certificates, finance, analytics, the platform console, and
the live-class engine. Those changes were not recorded in this file.
