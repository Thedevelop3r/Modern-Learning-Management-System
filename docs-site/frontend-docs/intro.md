---
sidebar_position: 1
title: Frontend overview
slug: /intro
---

# Frontend development

Modern LMS has one client: the Next.js web application in `web/`. There is no
mobile or desktop app; the web app covers every persona, on desktop and
phone browsers.

This section is for engineers working on that app: how it is laid out, how a
screen gets its data, how it is tested, and the recipe for adding a feature
end to end.

For the system-wide picture (which backend service the app talks to, and how
tenants are resolved), see [Architecture](/architecture/intro). For product
behaviour from a user's point of view, see the [User Guide](/users/intro).

## At a glance

| | |
|---|---|
| **Framework** | Next.js 15 (App Router), React 19, TypeScript |
| **UI** | MUI v6 with Emotion (`AppRouterCacheProvider` for SSR-safe styles). No Tailwind. |
| **Server state** | [TanStack Query](https://tanstack.com/query) v5 |
| **Client state** | React context: auth, platform auth, toasts. Local `useState` for everything else. |
| **HTTP** | A hand-written typed client: `src/lib/api/http.ts` plus one module per backend resource |
| **Auth** | A small BFF (Next.js route handlers) keeps refresh tokens in httpOnly cookies. Access tokens live only in memory. |
| **Tests** | [Vitest](https://vitest.dev) with jsdom and Testing Library |
| **Live classes** | WebRTC against the in-house SFU, a KaTeX whiteboard and Monaco for the shared IDE, all loaded lazily |

## Where things live

```
web/src/app/                    routes, one folder per persona
  provisioner/                  platform staff console (its own sign-in)
  organization/                 school admin console
  staff/  students/  guardian/  the other tenant personas
  live/[sessionId]/             the live-class room
  apply/                        public admission portal for applicants
  signup/  verify-email/        organisation signup
  api/                          BFF route handlers (auth, signup, applicant, fake mail)
web/src/components/shell/       AppShell, Sidebar, Topbar
web/src/components/ui/          design-system primitives (GlassCard, StatTile, DataTable, StatusChip, FadeUp, ...)
web/src/components/<feature>/   larger shared widgets (chat, mail, live, analytics, content, ...)
web/src/theme/                  MUI theme, design tokens, light/dark mode
web/src/lib/api/                typed API client: http.ts, types.ts, one module per resource
web/src/lib/auth/               AuthContext, PlatformAuthContext, cookie names
web/src/lib/personas.ts         every persona's navigation
web/src/lib/tenant.ts           which lms-api origin a request goes to
web/src/middleware.ts           route protection and the ?tenant= dev pin
```

## Commands

```bash
cd web
cp .env.example .env.local
npm install
npm run dev         # http://localhost:3000
npm run lint
npm run typecheck
npm test            # vitest
npm run build       # production build; run it before you open a PR
```

Read on in this order:

1. [App architecture](./architecture): routing, the shell, the BFF and tenant resolution.
2. [Data and state](./state-management): TanStack Query, auth and toasts.
3. [The feature module pattern](./feature-pattern): what one feature looks like in the code.
4. [Testing](./testing): what to test and how.
5. [Adding a feature](./adding-a-feature): the step-by-step recipe.
