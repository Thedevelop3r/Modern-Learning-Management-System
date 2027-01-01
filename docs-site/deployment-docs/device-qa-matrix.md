---
title: Device QA Matrix
---

# Device & Browser QA Matrix

Manual verification checklist for live classes and real-time media across desktop and mobile browsers. Run against a Docker Compose or staging deployment seeded with `scripts/seed_demo.py`.

| Scenario | Chrome | Firefox | Safari | Chrome Android | Safari iOS |
|---|:---:|:---:|:---:|:---:|:---:|
| Sign in & reload persistence | Pending | Pending | Pending | Pending | Pending |
| Join a live class with camera & mic | Pending | Pending | Pending | Pending | Pending |
| Screen share | Pending | Pending | Pending | n/a | n/a |
| TURN relay only (UDP blocked) | Pending | Pending | Pending | Pending | Pending |
| Browser push opt-in & click-through | Pending | Pending | Pending | Pending | n/a |

## Running the automated Playwright suite

1. Start the stack: `docker compose up -d --build`
2. Seed demo data: `python3 scripts/seed_demo.py`
3. Run Playwright from `web/`:

```bash
cd web
npx playwright install chromium firefox
npm run e2e
```
