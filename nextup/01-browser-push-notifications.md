<div align="center">

# 01 · Browser push notifications

![area](https://img.shields.io/badge/area-web%20%2B%20lms--api-6366F1) ![size](https://img.shields.io/badge/size-M-F59E0B) ![needs](https://img.shields.io/badge/needs-Firebase%20project-EF4444)

</div>

## Why

The backend already sends push notifications (assignment, class and meeting
reminders, announcements). The only thing that ever registered a device to
receive them was the Flutter app, and that app is gone. Today **no client
registers for push**, so every push the backend tries to send goes nowhere.
The web app needs to register browsers.

## What exists today

| Piece | Where | Notes |
|---|---|---|
| Device registry API | `backend/bins/lms-api/src/push.rs` | `POST /v1/me/devices` with `{ platform, token }`; `DELETE /v1/me/devices/{token}` |
| Device table | `device_registrations` (tenant DB) | `token` is unique; re-registering moves it to the new user |
| Sender | `backend/crates/push/src/lib.rs` | `Pusher` routes `Platform::Android` **and `Platform::Web`** to FCM, and `Platform::Ios` to APNs |
| FCM HTTP v1 client | `backend/crates/push/src/fcm.rs` | Drops tokens FCM reports as `UNREGISTERED` |
| Settings | `PushSettings` in `backend/crates/config/src/lib.rs` | `MLMS_PUSH__FCM_PROJECT_ID`, `MLMS_PUSH__FCM_CLIENT_EMAIL`, `MLMS_PUSH__FCM_PRIVATE_KEY` |
| Without credentials | `Pusher::log()` | Logs instead of sending, so local dev works with nothing configured |

> [!TIP]
> The server side is already done for the web. `Platform::Web` goes through
> FCM, so the job is almost entirely in `web/`.

## Plan

### 1. Firebase web config

1. In the Firebase project that the backend's service account belongs to,
   add a **Web app**. Note its `apiKey`, `projectId`, `messagingSenderId`
   and `appId`, and generate a **Web Push certificate (VAPID key)**.
2. Add public env vars to `web/.env.example`, with comments in the style of
   that file:

   ```bash
   NEXT_PUBLIC_FCM_API_KEY=
   NEXT_PUBLIC_FCM_PROJECT_ID=
   NEXT_PUBLIC_FCM_SENDER_ID=
   NEXT_PUBLIC_FCM_APP_ID=
   NEXT_PUBLIC_FCM_VAPID_KEY=
   ```

   These are public identifiers, not secrets, so `NEXT_PUBLIC_` is correct.
   When they're unset, the feature must switch itself off quietly.

### 2. Service worker

Create `web/public/firebase-messaging-sw.js`. It must be served from the site
root, which is why it lives in `public/`. It handles background messages and
notification clicks:

```js
self.addEventListener("push", (event) => {
  const data = event.data?.json() ?? {};
  const n = data.notification ?? {};
  event.waitUntil(
    self.registration.showNotification(n.title ?? "Modern LMS", {
      body: n.body,
      data: { url: data.data?.url ?? "/" },
      icon: "/favicon.ico",
    }),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(clients.openWindow(event.notification.data.url));
});
```

### 3. A registration module

- Create `web/src/lib/push/registerPush.ts`. Load the Firebase SDK with a
  **dynamic `import()`**, so it never lands in the shared bundle (see
  [App architecture](../docs-site/frontend-docs/architecture.md), "Heavy
  dependencies load lazily").
- Steps: check `"serviceWorker" in navigator` and `"PushManager" in window`,
  register the worker, call `getToken(messaging, { vapidKey, serviceWorkerRegistration })`,
  then `POST /v1/me/devices` with `{ platform: "web", token }`.
- Add the API call to `web/src/lib/api/` as `registerDevice` and
  `unregisterDevice`, each with a test, following the
  [feature pattern](../docs-site/frontend-docs/feature-pattern.md).

### 4. Ask at the right moment

> [!IMPORTANT]
> Never request notification permission on page load. Browsers penalise it,
> and users say no.

Add an **"Enable notifications"** switch to the notifications pages
(`web/src/app/{students,staff,guardian,organization}/notifications`). Only
call `Notification.requestPermission()` when the user turns it on. Show the
three states: on, off, and blocked in browser settings.

### 5. Sign-out

On `logout()` (`web/src/lib/auth/AuthContext.tsx`), call
`DELETE /v1/me/devices/{token}` before clearing the session, so a shared
school computer stops receiving the last user's notifications.

### 6. Payload links

Check what the backend puts in the FCM `data` for each notification kind in
`bins/workers/src/lib.rs` and `lms-api`'s notify calls. Add a `url` field
(for example `/students/quizzes`) so a click opens the right page.

## Tests

- [ ] Vitest: `registerDevice` and `unregisterDevice` send the right method, path and body
- [ ] Vitest: the registration module does nothing when the env vars are unset, or when `PushManager` is missing
- [ ] Backend: an existing `push.rs` integration test registering `platform: "web"` (add one if missing)
- [ ] Manual: Chrome and Firefox on desktop, and Chrome on Android. Get a reminder while the tab is closed, click it, and land on the right page.

## Done when

- [ ] A signed-in user can switch notifications on and receives a real push in a closed tab
- [ ] Signing out unregisters the browser
- [ ] With no Firebase config, the app behaves exactly as today, with no errors in the console
- [ ] `docs-site/users-docs/` explains how to turn notifications on, and `env.md` lists the new variables
- [ ] `npm run lint && npm run typecheck && npm test && npm run build` all pass
