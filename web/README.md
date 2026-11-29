# Modern LMS — web

Next.js + TypeScript + MUI frontend: the only client for Modern LMS
([ADR 0011](../docs/adr/0011-nextjs-web-client.md)). The root
[PROGRESS.md](../PROGRESS.md) lists what is wired to the real backend and
what is still a placeholder.

## Stack

- Next.js 15 (App Router), TypeScript
- MUI v6 + Emotion (`AppRouterCacheProvider` for SSR-safe styles)
- TanStack Query for server state
- No Tailwind — one styling system, not two

## Getting started

```bash
cp .env.example .env.local
npm install
npm run dev        # http://localhost:3000
npm run lint
npm run typecheck
npm test           # vitest
npm run build      # production build — run this before committing
```

See `.env.example` for every `NEXT_PUBLIC_*` variable this app reads
(mainly tenant resolution for local development), and the
[development guide](../docs/development.md) for running it alongside the
backend.

Sign-in (the landing page) talks to the real backend through
`/api/auth/login` (see `lib/tenant.ts` for how it picks a tenant in local
development). Every screen calls the real backend, except the four portal
overview pages, which still show sample data from `lib/mock-data.ts`.

## Layout

```
src/app/                 route groups per persona (provisioner, organization, staff, students, guardian), live/, apply/, signup/
src/app/api/auth/        tenant-user BFF route handlers (login, logout) — the only place the tenant refresh cookie is touched
src/app/api/platform-auth/ platform-staff BFF route handlers — same pattern, a separate auth domain/cookie
src/components/shell/    sidebar, topbar, app shell
src/components/ui/       design-system primitives (GlassCard, StatTile, Sparkline, DataTable, ...)
src/theme/                MUI theme, design tokens, dark/light mode
src/lib/api/             hand-authored typed client, one module per backend resource
src/lib/                 personas registry, auth/platform-auth/toast contexts, tenant resolution
src/middleware.ts        route protection + local-dev tenant resolution
```
