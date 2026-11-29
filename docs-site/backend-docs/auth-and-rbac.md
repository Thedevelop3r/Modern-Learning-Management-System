---
sidebar_position: 4
title: Auth & RBAC
---

# Authentication and authorization

## JWT-based auth (tenant side)

`mlms_auth` (`backend/crates/auth`) issues and verifies short-lived HMAC-signed **access tokens** (`AccessClaims`, carrying `sub` = user id, `sid` = session id, `tid` = tenant id) and handles opaque, hashed **refresh tokens**.

`lms-api`'s `AuthUser` extractor (`src/auth.rs`) does, in order, on every authenticated request:

1. Resolve the tenant from the `Host` header.
2. Require a `Bearer` token in `Authorization`, verify it.
3. **Reject the token if its `tid` claim doesn't match the resolved tenant** — a token from one organisation can never be used against another, even with a valid signature.
4. Check the `sessions` table (not revoked, not expired) joined to `users` (`status = 'active'`).

`authz.rs`'s `Access` extractor builds on `AuthUser`: it additionally rejects accounts with `must_change_password` set, loads the user's RBAC grants, and enforces two-factor requirements before letting the request through. `Access` exposes `.allows()`, `.require()`, `.require_anywhere()`, used throughout the route handlers.

Login (`POST /v1/auth/login`) checks email-or-username plus password with a **constant-time dummy-hash comparison** even for unknown accounts (so a timing side-channel can't reveal which emails exist), enforces per-IP rate limiting and a per-login-name lockout, and either starts a session directly or — if the account has 2FA enabled — returns a short-lived challenge instead.

## Two-factor authentication

TOTP-based (authenticator app) with recovery codes:

- `POST /v1/me/two-factor/setup` issues a secret → `POST /v1/me/two-factor/confirm` with a code turns it on and returns single-use recovery codes → `DELETE /v1/me/two-factor` turns it off.
- Sign-in with 2FA enabled is two steps: `POST /v1/auth/login` returns a `challenge` (valid 5 minutes); `POST /v1/auth/login/two-factor` with the challenge and a 6-digit code (or a recovery code) completes it.
- **Mandatory for admin-like permissions**: holding `org.settings.manage`, `role.assign`, or `user.manage` at any scope requires 2FA once `auth.require_admin_two_factor` is set — which [config validation](./multi-tenancy-and-config#config-validation) requires outside `local`. An admin who hasn't enrolled is blocked from every endpoint except enrolling.
- `DELETE /v1/users/{id}/two-factor` lets another admin reset a user's 2FA (forcing password sign-in + re-setup).

## Platform-staff auth is a separate namespace entirely

Tenant tokens and platform-staff tokens use **different signing secrets** (`auth.jwt_secret` vs `platform_auth.jwt_secret`), and [config validation](./multi-tenancy-and-config#config-validation) actively enforces that these two secrets, plus the live-room-token secret, are all different from each other. A tenant token can never pass as a platform-staff token, or vice versa, regardless of signature validity.

Platform-staff auth lives entirely in `platform-api` (`staff_auth.rs`, `staff.rs`) and isn't tied to any one organisation — platform staff manage the whole fleet (suspend/reactivate organisations, impersonate a tenant user, view audit logs, leave support notes). The first account is created at process startup from `platform_auth.bootstrap_email`/`bootstrap_password` if none exists yet. Rate limiting is separate too: signup/verification limits vs. platform-staff sign-in limits use independent limiters.

## RBAC model

`mlms_rbac` (`backend/crates/rbac`) is pure logic — no database or HTTP dependency.

- **Permission keys** are flat strings (`org.settings.manage`, `grade.edit`, `chat.moderate`, …) — 25 exist today, catalogued with a group and human description in `PERMISSIONS`, grouped under Organisation, People, Admissions, Academics, Teaching, Reports, Finance, Communication, Attendance, Library. The catalogue drives the role-editor UI and validates role definitions.
- **Wildcard**: `ALL = "*"` grants every permission — the organisation-owner role uses it. It's intentionally not itself a listed/assignable permission key.
- **Roles** are named bundles of permissions stored per tenant (`roles` table). System roles are seeded by tenant migrations; org admins create custom roles via `POST`/`PATCH`/`DELETE /v1/roles`.
- **Scopes** (`Organization | Campus | Department | Program | Course | Section`) let a role assignment apply everywhere in the org, or only within one subtree. A `Grant{scope_type, scope_id, permissions}` is checked against a `Resource{campus, department, program, course, section}`: an organisation-scoped grant always covers; a scoped grant without a matching `scope_id` covers nothing.
- **Checking**:
  - `allows(grants, permission, &resource)` — true if any grant both holds the permission (exact or wildcard) and covers the resource.
  - `holds_anywhere(grants, permission)` — ignores scope; used for list-then-filter endpoints and for deciding what a client UI shows.
  - `effective_permissions(grants)` — the full set of permission keys held anywhere (what `GET /v1/me` reports).
  - `covers_all(actor, target)` — ensures an actor managing another account's permissions (suspend, reset password) can never exceed what they themselves hold; only a wildcard holder can manage another wildcard holder.
- Checks run **in handler code** (`access.require(...)`), not middleware. `authz.rs::load_grants` queries `role_assignments JOIN roles JOIN users` fresh on every request — role-version caching in the token itself is a noted future optimisation, not yet implemented.

## Writing a new permission check

1. If this is genuinely a new capability, add a permission key to `mlms_rbac::keys` and an entry in `PERMISSIONS` (group + description) — don't reuse an existing key for something it doesn't actually mean.
2. In the handler, call `access.require(keys::YOUR_KEY, &Resource { .. })` (scoped) or `access.require_anywhere(keys::YOUR_KEY)` (unscoped) before doing anything else.
3. If the permission should be assignable to custom roles, it already is by default — the role editor's UI and `POST /v1/roles` validate against `PERMISSIONS` automatically.
4. Write a test that asserts a user **without** the permission gets a 403, alongside the happy path.
