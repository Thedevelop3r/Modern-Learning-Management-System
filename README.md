<div align="center">

# Modern LMS

**A free, open-source learning management system for schools, colleges and universities.**

![License: MIT](https://img.shields.io/badge/license-MIT-22C55E)
![Backend: Rust](https://img.shields.io/badge/backend-Rust-DEA584)
![Frontend: Next.js](https://img.shields.io/badge/frontend-Next.js-111111)
![Contributions welcome](https://img.shields.io/badge/contributions-welcome-6366F1)

</div>

Modern LMS lets any institution sign up, get its own isolated workspace,
and run its whole academic life from one web app: admissions, courses,
timetables, live classes, exams, grading, attendance, communication and
reports. Every organisation's data lives in its own database and storage
bucket. Everything is free, with no plans, billing or usage limits.

## Features

| Area | What you get |
|---|---|
| **Organisations** | Self-service signup, isolated workspace per organisation, campuses, departments, programs, custom domains, roles and permissions |
| **People** | Staff and student accounts generated from your own username and email formats, CSV import, guardians, two-factor sign-in |
| **Admissions** | Public admission portal with custom form questions, applicant accounts, entrance tests, merit lists and automatic emails |
| **Academics** | Courses, sections, timetables, enrolment with approvals, promotion between years, configurable grading scales |
| **Teaching** | Course content, video with adaptive streaming, assignments, quizzes, exams, gradebook with rubrics |
| **Live classes** | Built-in video classes and meetings: screen share, whiteboard with maths and code, polls, breakout rooms, waiting room, co-hosts, and a shared code editor that runs C, C++, Python and Java |
| **Day to day** | Attendance (including QR check-in), leave requests, timetabled reminders, notifications |
| **Communication** | Group and one-to-one chat with moderation, announcements, and a built-in mailbox for every member |
| **Records** | Report cards, transcripts, certificates and ID cards, fee invoices, analytics and at-risk flags |
| **Portals** | Separate views for administrators, teachers, students and guardians, plus a console for the people running the platform |

## Screenshots

The web app on the local Docker stack with the demo school from `scripts/seed_demo.py`. The images are captured with `scripts/screenshots/capture.mjs`.

<table>
<tr><td width="50%"><img src="screenshots/05-org-overview.png" alt="Organisation: overview"><br><sub>Organisation: overview</sub></td><td width="50%"><img src="screenshots/23-teacher-overview.png" alt="Teacher: overview"><br><sub>Teacher: overview</sub></td></tr>
<tr><td width="50%"><img src="screenshots/27-student-overview.png" alt="Student: overview"><br><sub>Student: overview</sub></td><td width="50%"><img src="screenshots/36-platform-overview.png" alt="Platform console: overview"><br><sub>Platform console: overview</sub></td></tr>
</table>

<details>
<summary><b>Sign-in, signup and public pages</b> (4)</summary>

<table>
<tr><td width="50%"><img src="screenshots/01-sign-in.png" alt="Sign in"><br><sub>Sign in</sub></td><td width="50%"><img src="screenshots/02-organisation-signup.png" alt="Organisation signup"><br><sub>Organisation signup</sub></td></tr>
<tr><td width="50%"><img src="screenshots/03-platform-sign-in.png" alt="Platform console: sign in"><br><sub>Platform console: sign in</sub></td><td width="50%"><img src="screenshots/04-admission-portal-public.png" alt="Admission portal (public)"><br><sub>Admission portal (public)</sub></td></tr>
</table>

</details>

<details>
<summary><b>Organisation admin</b> (18)</summary>

<table>
<tr><td width="50%"><img src="screenshots/05-org-overview.png" alt="Organisation: overview"><br><sub>Organisation: overview</sub></td><td width="50%"><img src="screenshots/06-org-timetable.png" alt="Organisation: timetable"><br><sub>Organisation: timetable</sub></td></tr>
<tr><td width="50%"><img src="screenshots/07-org-students.png" alt="Organisation: students"><br><sub>Organisation: students</sub></td><td width="50%"><img src="screenshots/08-org-staff.png" alt="Organisation: staff"><br><sub>Organisation: staff</sub></td></tr>
<tr><td width="50%"><img src="screenshots/09-org-admissions.png" alt="Organisation: admissions"><br><sub>Organisation: admissions</sub></td><td width="50%"><img src="screenshots/10-org-admission-portal-settings.png" alt="Organisation: admission portal settings"><br><sub>Organisation: admission portal settings</sub></td></tr>
<tr><td width="50%"><img src="screenshots/11-org-programs.png" alt="Organisation: programs"><br><sub>Organisation: programs</sub></td><td width="50%"><img src="screenshots/12-org-courses.png" alt="Organisation: courses"><br><sub>Organisation: courses</sub></td></tr>
<tr><td width="50%"><img src="screenshots/13-org-grading.png" alt="Organisation: grading"><br><sub>Organisation: grading</sub></td><td width="50%"><img src="screenshots/14-org-library.png" alt="Organisation: library"><br><sub>Organisation: library</sub></td></tr>
<tr><td width="50%"><img src="screenshots/15-org-certificates.png" alt="Organisation: certificates"><br><sub>Organisation: certificates</sub></td><td width="50%"><img src="screenshots/16-org-analytics.png" alt="Organisation: analytics"><br><sub>Organisation: analytics</sub></td></tr>
<tr><td width="50%"><img src="screenshots/17-org-finance.png" alt="Organisation: finance"><br><sub>Organisation: finance</sub></td><td width="50%"><img src="screenshots/18-org-leave-requests.png" alt="Organisation: leave requests"><br><sub>Organisation: leave requests</sub></td></tr>
<tr><td width="50%"><img src="screenshots/19-org-mail.png" alt="Organisation: mail"><br><sub>Organisation: mail</sub></td><td width="50%"><img src="screenshots/20-org-settings.png" alt="Organisation: settings"><br><sub>Organisation: settings</sub></td></tr>
<tr><td width="50%"><img src="screenshots/21-org-students-light.png" alt="Organisation: students (light theme)"><br><sub>Organisation: students (light theme)</sub></td><td width="50%"><img src="screenshots/22-org-courses-light.png" alt="Organisation: courses (light theme)"><br><sub>Organisation: courses (light theme)</sub></td></tr>
</table>

</details>

<details>
<summary><b>Teacher</b> (4)</summary>

<table>
<tr><td width="50%"><img src="screenshots/23-teacher-overview.png" alt="Teacher: overview"><br><sub>Teacher: overview</sub></td><td width="50%"><img src="screenshots/24-teacher-classes.png" alt="Teacher: classes"><br><sub>Teacher: classes</sub></td></tr>
<tr><td width="50%"><img src="screenshots/25-teacher-gradebook.png" alt="Teacher: gradebook"><br><sub>Teacher: gradebook</sub></td><td width="50%"><img src="screenshots/26-teacher-messages.png" alt="Teacher: messages"><br><sub>Teacher: messages</sub></td></tr>
</table>

</details>

<details>
<summary><b>Student</b> (9)</summary>

<table>
<tr><td width="50%"><img src="screenshots/27-student-overview.png" alt="Student: overview"><br><sub>Student: overview</sub></td><td width="50%"><img src="screenshots/28-student-courses.png" alt="Student: courses"><br><sub>Student: courses</sub></td></tr>
<tr><td width="50%"><img src="screenshots/29-student-calendar.png" alt="Student: calendar"><br><sub>Student: calendar</sub></td><td width="50%"><img src="screenshots/30-student-quizzes.png" alt="Student: quizzes"><br><sub>Student: quizzes</sub></td></tr>
<tr><td width="50%"><img src="screenshots/31-student-exams.png" alt="Student: exams"><br><sub>Student: exams</sub></td><td width="50%"><img src="screenshots/32-student-invoices.png" alt="Student: invoices"><br><sub>Student: invoices</sub></td></tr>
<tr><td width="50%"><img src="screenshots/33-student-live-classes.png" alt="Student: live classes"><br><sub>Student: live classes</sub></td><td width="50%"><img src="screenshots/34-student-messages.png" alt="Student: messages"><br><sub>Student: messages</sub></td></tr>
<tr><td width="50%"><img src="screenshots/39-student-overview-phone.png" alt="Student: overview (phone)"><br><sub>Student: overview (phone)</sub></td></tr>
</table>

</details>

<details>
<summary><b>Guardian</b> (1)</summary>

<table>
<tr><td width="50%"><img src="screenshots/35-guardian-overview.png" alt="Guardian: overview"><br><sub>Guardian: overview</sub></td></tr>
</table>

</details>

<details>
<summary><b>Platform console (provisioner)</b> (3)</summary>

<table>
<tr><td width="50%"><img src="screenshots/36-platform-overview.png" alt="Platform console: overview"><br><sub>Platform console: overview</sub></td><td width="50%"><img src="screenshots/37-platform-organizations.png" alt="Platform console: organizations"><br><sub>Platform console: organizations</sub></td></tr>
<tr><td width="50%"><img src="screenshots/38-platform-migrations.png" alt="Platform console: migrations"><br><sub>Platform console: migrations</sub></td></tr>
</table>

</details>

## Quick start

You need [Docker](https://docs.docker.com/get-docker/) with Compose v2.
From the repository root:

```sh
docker compose up -d --build
```

The first build takes a while. When it finishes, everything is running:

| Open | What it is |
|---|---|
| http://localhost:3000 | The web app (sign in or create an organisation) |
| http://localhost:3000/signup | Create an organisation |
| http://localhost:3000/platform-login | Platform console, sign in as `mlmsadmin` / `mlmspassword` |
| http://localhost:8025 | Mailpit, where every email sent locally arrives |

Want sample data? Run `python scripts/seed_demo.py` to create a demo
school called `greenfield`.

Stop everything with `docker compose down`. Add `-v` to also delete the
data.

### Standalone self-hosting (single independent organisation)

Want to self-host Modern LMS for **one institution** without `platform-api`,
`provisioner`, or wildcard subdomains? Run the standalone Compose stack:

```sh
docker compose -f infra/docker/compose.standalone.yaml up -d --build
```

- **Browser wizard:** open http://localhost:3000 (it redirects to `/setup`),
  enter the one-time setup token printed in `lms-api`'s startup logs (or set
  `STANDALONE_SETUP_TOKEN`), and create your institution and Owner account.
- **Automated / headless:** set `STANDALONE_ORG_NAME`,
  `STANDALONE_OWNER_EMAIL`, and `STANDALONE_OWNER_PASSWORD` before starting so
  `migrator bootstrap-standalone` initializes the instance automatically and
  locks `/setup`.

See the **[standalone self-hosting guide](docs-site/deployment-docs/standalone-self-hosting.md)**
for Docker, Helm (`global.deploymentMode: standalone`), and environment
variable details.

> [!IMPORTANT]
> This setup uses development passwords and secrets. It is for trying the
> project and developing it, not for real use. A real deployment needs its
> own secrets, email service and domain. See [env.md](env.md), "Production
> requirements".

To run the backend or frontend outside Docker, see the
**[development guide](docs/development.md)**.

## How it works

```
                    ┌─────────────────────┐
  Browser ─────────▶│  web (Next.js)      │
     │              └─────────┬───────────┘
     │                        │
     ├──────────────▶ platform-api ── signup, platform console
     ├──────────────▶ lms-api ─────── everything inside an organisation
     └── WebRTC ────▶ media-sfu ───── live classes

  provisioner   creates each organisation's database and bucket
  workers       reminders, migration checks, video transcoding
  migrator      database schema upgrades

  PostgreSQL (one database per organisation) · S3 storage (one bucket per
  organisation) · NATS · Valkey/Redis · coturn · Piston (code runner)
```

| Part | Technology |
|---|---|
| Backend | Rust, Axum, SQLx, Tokio |
| Frontend | Next.js 15, React, TypeScript, MUI |
| Data | PostgreSQL 17, S3-compatible storage, Valkey (Redis), NATS JetStream |
| Live classes | Own WebRTC SFU written in Rust (`str0m`), coturn for TURN |
| Packaging | Docker and Docker Compose |

The reasoning behind the main choices is recorded in
[docs/adr](docs/adr/README.md).

## Repository layout

```
backend/      Rust workspace: services in bins/, shared code in crates/, SQL migrations
web/          Next.js web app, the only client
infra/docker/ Dockerfiles and the Compose stack
docs/         Development guide, decision records, design plans and spikes
docs-site/    Documentation website (Docusaurus)
nextup/       Build guides for open work, ready for contributors
scripts/      Demo data, end-to-end checks, screenshot capture
screenshots/  Screenshots of the web app
```

## Documentation

| Document | What it covers |
|---|---|
| [Development guide](docs/development.md) | Running each part, trying features, tests and troubleshooting |
| [env.md](env.md) | Every setting, with defaults |
| [ORGANIZATION-MANUAL.md](ORGANIZATION-MANUAL.md) | How a school uses the system day to day |
| [PLAN.md](PLAN.md) | Goals, architecture and roadmap |
| [PROGRESS.md](PROGRESS.md) | What is built, what is partly built, and what is next |
| [CHANGELOG.md](CHANGELOG.md) | Notable changes |
| [docs/adr/](docs/adr/README.md) | Architecture decision records |
| [docs/plans/](docs/plans/0001-signup-admissions-mail.md) | Design record for signup, the admission portal and mail |
| [docs-site/](docs-site/) | The full documentation website: users, API, backend, frontend, deployment |

To read the documentation website locally:

```sh
cd docs-site
npm install
npm start
```

## Contributing

Contributions are welcome: code, documentation, translations and bug
reports. Start with [CONTRIBUTING.md](CONTRIBUTING.md), then pick an open
task from [nextup/](nextup/README.md). Everyone taking part is expected to
follow the [Code of Conduct](CODE_OF_CONDUCT.md).

Found a security problem? Please report it privately, as described in
[SECURITY.md](SECURITY.md).

## License

Modern LMS is released under the [MIT License](LICENSE).

## Author

Created and maintained by **Bilal Amjad**.
