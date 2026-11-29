# 0011. Next.js web app as the only client

- **Status:** Accepted
- **Date:** 2026-11-16
- **Plan reference:** PLAN.md §2, §4

## Context

The product's users are school staff, students and parents, almost always
working in a browser on a desktop or a phone. Building and maintaining
separate native apps for every platform costs far more than it returns for
a project of this size.

## Decision

- The **only client** is the Next.js web app in `web/`: Next.js 15 (App
  Router), React 19, TypeScript, MUI v6 with Emotion, and TanStack Query.
- Signup, the admission portal and the platform console live in the same
  app. There is no separate marketing site.
- Auth uses a small BFF inside the app. Next.js route handlers keep refresh
  tokens in httpOnly cookies; access tokens are held only in memory.

## Alternatives considered

- **Native mobile apps alongside the web app.** Two clients for a small
  group of maintainers, with every feature built twice.
- **A PWA wrapper now.** Possible later; nothing needs it yet.

## Consequences

- One frontend codebase and one set of patterns ([frontend docs](../../docs-site/frontend-docs/intro.md)).
- No native mobile or desktop apps. Push notifications, camera QR check-in
  and offline access are limited to what the browser offers.
- Bundle size matters on low-end school devices: heavy libraries (Monaco,
  KaTeX, WebRTC) load lazily, inside the screens that need them.
