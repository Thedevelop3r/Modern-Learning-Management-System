<div align="center">

# 06 · Browser end-to-end tests and device QA

![area](https://img.shields.io/badge/area-web%20%2B%20infra-6366F1) ![size](https://img.shields.io/badge/size-M-F59E0B) ![needs](https://img.shields.io/badge/needs-Docker-64748B)

</div>

## Why

The backend has 396 integration tests against real containers, and the web
app has 243 unit tests. Nothing drives the **real app in a real browser**.
Bugs like "the page stays empty after a reload" (guide 02) or a broken menu
link only show up by hand. Live classes (camera, microphone, screen share)
have never been tested in a real browser at all.

## What exists today

| Piece | Where |
|---|---|
| The full stack in one command | `docker compose up -d --build` |
| An API-level end-to-end script (53 checks) | `scripts/phase1_e2e.sh` |
| A development fake inbox, for reading signup emails without real mail | `/fake-email`, plus Mailpit at `http://localhost:8025` |
| Web unit tests | `web/` (Vitest) |

## Plan

### 1. Add Playwright

```bash
cd web
npm i -D @playwright/test
npx playwright install chromium firefox
```

- Put the config in `web/playwright.config.ts`, with `baseURL: "http://localhost:3000"`.
  Don't start a web server from the config: the tests run against the
  Compose stack.
- Put tests in `web/e2e/`, kept apart from Vitest's files. Add
  `exclude: ["e2e/**"]` to `vitest.config.ts`.
- Add the script `"e2e": "playwright test"`.

### 2. Seed data through the API, not the UI

Write `web/e2e/fixtures.ts`, which creates a fresh organisation for each
test file through platform-api (`POST /v1/signup`), verifies it, waits for
provisioning, and returns its slug and owner credentials. Follow the same
steps as `scripts/phase1_e2e.sh`. A unique slug per run keeps tests
independent.

### 3. The first flows

| Flow | Checks |
|---|---|
| Sign in and reload | Sign in as the owner, open `/organization/students`, reload, and the list is still there |
| Students CRUD | Add a student; it appears in the list with a generated student ID |
| Course to section | Create a program, course, offering and section; enrol the student |
| Student view | Sign in as the student; the course shows under enrolments |
| Platform console | `/platform-login` as the bootstrap admin; the organisation is listed |
| Admission portal | Open the portal, and an applicant signs up through the fake inbox |
| Every nav link | For each persona, visit every `personas.ts` link and assert no error page |

### 4. Live class smoke test

Chromium can fake a camera and microphone:

```ts
use: {
  launchOptions: {
    args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"],
  },
},
```

Open the same session as host and as student in two browser contexts.
Assert that the student receives a video track
(`video.readyState >= 2` on the remote element).

### 5. The manual device matrix

Some things automation can't cover. Record each run in
`docs-site/deployment-docs/` as a table:

| | Chrome | Firefox | Safari | Chrome Android | Safari iOS |
|---|:-:|:-:|:-:|:-:|:-:|
| Join a class with camera | | | | | |
| Screen share | | | | n/a | n/a |
| TURN only (UDP blocked) | | | | | |

## Tests

This guide *is* tests. Additionally:

- [ ] `npm run e2e` passes three times in a row against a fresh stack (no flakes)
- [ ] Each test cleans up nothing and depends on nothing: it uses its own organisation

## Done when

- [ ] `web/e2e/` has the flows above, and the README "Checks" section explains how to run them
- [ ] The live-class smoke test passes in Chromium
- [ ] The device matrix has been filled in once and committed
