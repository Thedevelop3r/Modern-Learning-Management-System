---
sidebar_position: 2
title: App architecture
---

# App architecture

## Routing and personas

The app uses the Next.js App Router. Each persona is a top-level route
folder with its own `layout.tsx`, which wraps every page in the shared
`AppShell`:

```tsx
// src/app/organization/layout.tsx
import AppShell from "@/components/shell/AppShell";

export default function OrganizationLayout({ children }: { children: React.ReactNode }) {
  return (
    <AppShell personaKey="organization" title="Organization console">
      {children}
    </AppShell>
  );
}
```

| Route prefix | Who | Signs in with |
|---|---|---|
| `/provisioner` | Platform staff | `/platform-login` (platform-api) |
| `/organization` | School admins | `/` (the organisation's lms-api) |
| `/staff` | Teachers and other staff | `/` |
| `/students` | Students | `/` |
| `/guardian` | Parents and guardians | `/` |
| `/live/[sessionId]` | Anyone in a live class | `/` |
| `/apply` | Admission applicants | `/apply/signin` (its own session) |
| `/signup`, `/verify-email` | New organisations | public |

`AppShell` draws the sidebar (desktop), the bottom navigation (mobile) and the
top bar. Both menus come from the persona's `nav` list in
`src/lib/personas.ts`. **To add a page to a menu, add one `NavItem` there.**

## Two backends, two auth domains

| Backend | Used by | Origin comes from |
|---|---|---|
| `lms-api` (one per organisation, chosen by `Host`) | every tenant persona | `src/lib/tenant.ts` |
| `platform-api` (one for the whole platform) | `/provisioner`, signup | `src/lib/platformApi.ts` |

The two domains never share a session. Each has its own refresh cookie
(`src/lib/auth/cookies.ts`) and its own React context (`AuthContext` and
`PlatformAuthContext`).

## The BFF: where tokens live

The browser never sees a refresh token.

1. The sign-in form posts to a route handler in this app, `POST /api/auth/login`.
2. That handler calls `lms-api`, stores the **refresh token in an httpOnly
   cookie**, and returns only the **access token** and the signed-in user.
3. `AuthContext` keeps the access token **in memory**. Pages send it as a
   bearer token on calls straight to `lms-api`.
4. `POST /api/auth/refresh` exchanges the cookie for a new access token when
   needed. Concurrent calls share one request, because the backend revokes a
   session whose refresh token is presented twice.

```
browser ──POST /api/auth/login──▶ Next.js route handler ──▶ lms-api /v1/auth/login
        ◀── { accessToken, me } + Set-Cookie: refresh (httpOnly) ──
browser ──GET /v1/... Authorization: Bearer <access>──────▶ lms-api
```

Add a route handler under `src/app/api/` only when a call needs a cookie or a
secret. Ordinary authenticated reads and writes go straight from the browser
to `lms-api`. For handlers that do proxy, use the `tenantRoute` and
`platformRoute` helpers (`src/lib/tenantRoute.ts`, `src/lib/platformRoute.ts`).
They turn an `ApiError` into `{ detail }` with the backend's status, and an
unreachable backend into a 502.

## Tenant resolution

`lms-api` picks the organisation from the request's `Host` header.
`src/lib/tenant.ts` builds that origin:

| Setting | Effect |
|---|---|
| `NEXT_PUBLIC_API_HOST_TEMPLATE="{tenant}.api.example.com"` | Production: one subdomain per organisation |
| `NEXT_PUBLIC_DEV_TENANT_HOST=localhost:8080` | Local dev: every request goes to one host |
| `TENANT_API_INTERNAL_HOST=lms-api:8080` | Server side only, under Compose. The tenant travels in `X-Forwarded-Host` instead (`tenantForwardedHeaders`). |

In the browser, `clientApiOrigin()` (`src/lib/api/clientOrigin.ts`) reads the
`mlms_tenant` cookie. Adding `?tenant=<slug>` to any URL sets that cookie (see
`src/middleware.ts`), and the sign-in form sets it too.

## Route protection

`src/middleware.ts` redirects to the right sign-in page when the matching
refresh cookie is **missing**. It cannot tell whether a cookie is still
valid; that would cost a backend round trip on every request. A page with an
expired cookie loads and then gets 401s from its data calls.

## Styling

- One system: MUI's `sx` prop and the theme in `src/theme/`. Read colours,
  radii and spacing from the theme or `tokens.ts`; never hard-code hex values
  in pages.
- Light and dark mode both have to work. Check both before you open a PR.
- Animations use Emotion `keyframes` (see `components/ui/FadeUp.tsx`) and
  respect `prefers-reduced-motion`. There is no animation library.

## Heavy dependencies load lazily

Monaco (the live IDE) and KaTeX (whiteboard maths) only load inside the live
room. Monaco is imported from `monaco-editor/editor/editor.api`, not the
package root, so the bundle doesn't pull in every language service. Keep new
heavy libraries behind `next/dynamic` or a dynamic `import()` in the screen
that needs them.
