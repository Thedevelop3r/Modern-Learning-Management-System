<div align="center">

# 02 · Keep users signed in across page reloads

![area](https://img.shields.io/badge/area-web-6366F1) ![size](https://img.shields.io/badge/size-S-22C55E) ![needs](https://img.shields.io/badge/needs-nothing-64748B)

</div>

## Why

The access token lives only in memory (`AuthContext`), by design. After a
full page load (a refresh, a bookmark, or a link opened in a new tab), it's
gone. The refresh cookie is still there, so `middleware.ts` lets the page
through, but **only the live-class room calls `restore()`**. Every other
page waits on `enabled: !!accessToken`, which never becomes true, so its
data never loads until the user signs in again.

## What exists today

| Piece | Where |
|---|---|
| `restore()`: exchanges the httpOnly refresh cookie for a new access token. Concurrent calls share one request. | `web/src/lib/auth/AuthContext.tsx` |
| The BFF refresh route, with a grace window for racing refreshes | `web/src/app/api/auth/refresh/route.ts`, `lib/auth/refreshGrace.ts` |
| The one caller today | `web/src/app/live/[sessionId]/page.tsx` |
| The platform console's equivalent | `web/src/lib/auth/PlatformAuthContext.tsx` |
| Route protection (checks only that the cookie exists) | `web/src/middleware.ts` |

## Plan

1. **Restore once, at the shell.** In `web/src/components/shell/AppShell.tsx`
   (it wraps every tenant persona), add:

   ```tsx
   const { status, restore } = useAuth();
   const router = useRouter();
   const pathname = usePathname();

   useEffect(() => {
     if (status !== "anonymous") return;
     restore().then((ok) => {
       if (!ok) router.replace(`/?next=${encodeURIComponent(pathname)}`);
     });
   }, [status, restore, router, pathname]);
   ```

   `restore()` already de-duplicates concurrent calls, so React's strict-mode
   double effects are safe.

2. **Don't flash an empty page.** While `status !== "authenticated"`, render
   a small full-height loading state in the shell instead of `children`.

3. **Return to where the user was.** The landing page (`web/src/app/page.tsx`)
   should honour `?next=` after sign-in, if it doesn't already. Only accept
   paths that start with `/` (no `//`), to avoid an open redirect.

4. **Do the same for `/provisioner`** with `usePlatformAuth()`, if its layout
   doesn't restore already.

5. **Remove the special case** in the live room, if the shell now covers it
   (the room may not use `AppShell`; check before removing).

6. **Optional follow-up:** refresh the access token shortly before it expires
   (the login response carries `expiresIn`), so a long session doesn't hit a
   401 halfway through a form.

## Tests

- [ ] Vitest: a test that renders the shell with a mocked `fetch` and checks `/api/auth/refresh` is called once, and that children render after it resolves
- [ ] Vitest: a failed restore redirects to `/?next=...`
- [ ] Manual: sign in, open `/organization/students`, press <kbd>F5</kbd>, and the list loads
- [ ] Manual: delete the `mlms_refresh` cookie in dev tools, press <kbd>F5</kbd>, and you land on sign-in. After signing in, you're back on the same page.

## Done when

- [ ] Reloading any persona page keeps the user signed in while the refresh cookie is valid
- [ ] An expired or revoked cookie sends the user to sign-in and back again
- [ ] No page shows a permanently empty or loading state after a reload
- [ ] All four web checks pass
