# Plan 0001: Organisation signup, admission portal, applicant accounts, fake email and LMS mailboxes

**Status:** implemented (approved 2026-10-24, see §11) · **Date:** 2026-10-24

This is the design record for these features. The code comments that cite its sections (for example "§3.3") point here.

## 1. Goal

A new organisation can sign up from the website, then run its own admission portal: page content, announcements and an application form. A student signs up on that portal with their own email address, or with a **fake email** created for them because the project is still in development. They verify the account, apply and track the result. When the organisation accepts the student, the system creates an **LMS account with its own mailbox** (for example `ali.raza@lgs.mail.modernlms.localhost`). It sends the sign-in details to the student's personal or fake inbox. The student then signs in to the LMS dashboard with that LMS address and can send, receive and manage mail there.

### Decisions already made (2026-10-24)

| Question | Decision |
|---|---|
| Where fake inboxes live | **Platform-wide**: one fake mail service in the control database, read at `/fake-email-signin` on the main site. One fake inbox can apply to any number of organisations. |
| Who an LMS mailbox can mail | **LMS + fake + external**: same-organisation LMS addresses and fake inboxes are delivered internally. Anything else goes out over SMTP (Mailpit in dev). |
| Applicant accounts | **Per organisation**: signup, verification, applications and status all live on that organisation's own portal and database. |
| Delivery | This plan first, then build phase by phase on one branch, committing and pushing each phase. |

## 2. What already exists (and is reused)

| Area | Today | Reused as |
|---|---|---|
| Org signup | `platform-api` `POST /v1/signup`, `/verify`, `/resend`, `/organizations/{slug}/status`; the provisioner creates the tenant DB, bucket and owner. **No frontend page.** | Unchanged API, plus new web pages and a fake-email option |
| Admissions | `lms-api/admissions.rs`: anonymous `POST /v1/public/applications`, documents, review queue, entrance test, merit list, funnel, `accept` → `insert_student` (+ offer letter, + `send_credentials`) | Extended: applications gain an `applicant_id`, form answers and status emails; `accept` creates a mailbox |
| Public apply page | `web/src/app/apply` (anonymous form) | Replaced by the portal (§6) |
| Account templates | `accounts.rs` generates the ID, username and email from per-org patterns | Username and ID come from the template; the **email for portal admissions is the LMS mailbox address** (§3.3) |
| Announcements | `announcements` table, scoped `organization`/`department`/`section` | Gains `audience = 'public'`, shown on the portal |
| Custom fields | `custom_field_definitions` (`staff`/`student`) | Gains `applies_to = 'application'`, plus `required`, `textarea` and `checkbox`, as the admission form builder |
| Mail | `mlms_mail::Mailer` (SMTP or in-memory) | Wrapped by a new **mail router** (§3.1) |
| Login | `lms-api` `/v1/auth/login` by email or username; forced password change on a temporary password | Unchanged; the LMS address *is* the user's email |

## 3. Architecture

```
                         ┌──────────────── control DB ────────────────┐
  /signup, /verify-email │ organizations, signups (existing)          │
  /fake-email-signin ───▶│ fake_mailboxes, fake_mail_messages   (new) │
        platform-api     └───────────────▲────────────────────────────┘
             │                           │ insert (fake recipient)
             ▼                           │
      ┌─────────────── mlms-mailroute (new crate) ───────────────┐
      │ route(recipient):                                         │
      │  *@{fake_mail.domain}              → fake_mail_messages   │
      │  *@{slug}.mail.{platform_domain}   → that tenant's        │
      │                                       mail_messages       │
      │  anything else                     → Mailer (SMTP/Mailpit)│
      └──────────────▲────────────────────────────────────────────┘
             │       │ send()
         lms-api ────┘      ┌──────────── tenant DB (per org) ─────────────┐
  {slug}.…/apply  ─────────▶│ applicants, applicant_codes            (new) │
  /students/mail etc. ─────▶│ admission_portal, application_answers  (new) │
                            │ mailboxes, mail_messages               (new) │
                            │ applications (+applicant_id), users, …       │
                            └──────────────────────────────────────────────┘
```

### 3.1 Mail router (`crates/mailroute`, new)

One function used by both `platform-api` and `lms-api`, in place of calling `Mailer` directly for anything user-facing:

```rust
pub async fn deliver(&self, msg: OutgoingMessage) -> Result<Vec<Delivery>, MailError>
// OutgoingMessage { from: Address, to: Vec<Address>, cc, subject, text, reply_to_message_id: Option<Uuid> }
// Delivery = Fake { mailbox_id } | Lms { tenant_id, mailbox_id } | Smtp | Bounced { reason }
```

- **Fake** (`domain == fake_mail.domain`): inserts a row into `fake_mail_messages` if the mailbox exists, otherwise `Bounced("no such fake mailbox")`.
- **LMS** (`domain == {slug}.mail.{platform_domain}`): looks up the tenant by slug in the control DB, then the mailbox by address in that tenant's DB through the existing tenant pool cache, and inserts into its inbox. Unknown address → `Bounced`. A bounce for LMS-originated mail is written back to the sender's inbox as a "Delivery failed" message.
- **SMTP**: everything else goes through the existing `Mailer` (Mailpit locally, so nothing leaves the machine in dev).
- Existing system mail (signup verification, password reset, credentials) is switched over to the router, so it lands in fake or LMS inboxes when addressed to them.

### 3.2 Fake email (platform-wide, dev only)

- Config: `fake_mail.enabled` (default **true in `local`, false elsewhere**; services refuse to start with it on in `production` unless `fake_mail.allow_in_production=true`) and `fake_mail.domain` (default `fakemail.localhost`).
- A mailbox is created **by the backend**: the address is `{first}.{last}.{4 random chars}@fakemail.localhost` (de-duplicated) and the password is random (shown once). It's created from:
  - the student portal signup's **"Use a fake email"** checkbox (`lms-api`, which writes to the control DB through the shared crate), and
  - the org signup page's same checkbox, for the admin (`platform-api`), and
  - `POST /v1/fake-mail/mailboxes` directly, from the `/fake-email-signin` page's "Create a fake inbox" link.
- Sign-in issues a separate short-lived JWT (audience `fake-mail`, secret `fake_mail.jwt_secret`), held in its own HttpOnly cookie on the web side. It never grants anything in the LMS.
- Inbox operations: list (folder `inbox`/`sent`/`trash`, search, paging), read (marks read), mark unread, move to trash, delete forever, empty trash, and compose/reply (routed through §3.1, so a fake inbox can mail an LMS address and vice versa).
- Every fake-mail page carries a fixed **"Development fake inbox — not real email"** banner.

### 3.3 LMS mailboxes (per organisation)

- Domain: **`{slug}.mail.{platform_domain}`** (`lgs.mail.modernlms.localhost`), a mail subdomain under the organisation's own slug. The slug is enough to find the tenant, so routing needs no new registry. Custom domains can map onto it later.
- Address: `{username}@{slug}.mail.{platform_domain}`. For students admitted through the portal, this **is** `users.email`, so it's what they sign in with. Existing users (staff, owners, CSV-imported students) get a mailbox lazily the first time they open Mail, using the same rule. Their sign-in email is untouched.
- **Shared mailboxes:** each org is provisioned with `admissions@…` (members: anyone holding `admissions.review`) and `no-reply@…` (send-only, for automated mail). Members switch between their own and shared mailboxes in the UI.
- Message storage is **one row per mailbox copy** (sender's `sent` + each recipient's `inbox`), so deleting from one mailbox never affects anyone else's. `thread_id` groups replies.
- Operations: folders `inbox`/`sent`/`drafts`/`trash`, list with search and unread-only filter, read (marks read), mark read/unread, star, move to trash/restore, delete forever, empty trash, save/update/discard draft, send, reply, reply-all, forward. Unread count badge in the shell.
- Limits: plain text only (rendered as text, never HTML, so no XSS surface), subject ≤ 200, body ≤ 50 000 chars, ≤ 50 recipients, a per-user send rate limit, and a per-org external-send limit. Attachments are **out of scope for this plan** (a follow-up can reuse `storage.rs`'s presigned uploads).
- Permissions: a user only ever sees their own mailbox and shared mailboxes they're a member of. New permission `mail.manage_shared` (owner/admin) edits shared-mailbox membership. No one, including the owner, can read another person's personal mailbox through the API.

### 3.4 Applicant accounts (per organisation)

- Separate from `users`: applicants are not members of the org, have no RBAC and can't reach any LMS endpoint. Their token has audience `applicant`, signed with the tenant's existing auth secret but rejected by the `Access` extractor.
- Signup: `display_name`, then either **(a)** their own `email` + `password`, or **(b)** the **"Use a fake email"** checkbox, where the backend creates the fake mailbox and uses that address and the generated password for the applicant account too. Both are shown once, with a link to `/fake-email-signin`.
- Verification: a 6-digit code (hashed, 15-minute expiry, 5 attempts, resend at most once a minute) is emailed through the router, so a fake address receives it in the fake inbox. The account can't apply until it's verified.
- Sign-in, forgot-password (code-based, same mechanism) and sign-out are on the portal.

## 4. Data model (new migrations)

### Control DB

```sql
CREATE TABLE fake_mailboxes (
  id uuid PRIMARY KEY, address text UNIQUE NOT NULL, display_name text NOT NULL,
  password_hash text NOT NULL, created_via text NOT NULL CHECK (created_via IN ('portal','org_signup','direct')),
  created_at timestamptz NOT NULL DEFAULT now(), last_sign_in_at timestamptz);
CREATE TABLE fake_mail_messages (
  id uuid PRIMARY KEY, mailbox_id uuid NOT NULL REFERENCES fake_mailboxes ON DELETE CASCADE,
  folder text NOT NULL CHECK (folder IN ('inbox','sent','trash')), from_address text NOT NULL,
  to_addresses text[] NOT NULL, subject text NOT NULL, body text NOT NULL, thread_id uuid NOT NULL,
  read_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
```

### Tenant DB

```sql
CREATE TABLE applicants (
  id uuid PRIMARY KEY, email text UNIQUE NOT NULL, display_name text NOT NULL, password_hash text NOT NULL,
  uses_fake_email boolean NOT NULL DEFAULT false, email_verified_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE applicant_codes (
  applicant_id uuid NOT NULL REFERENCES applicants ON DELETE CASCADE,
  purpose text NOT NULL CHECK (purpose IN ('verify','reset')), code_hash text NOT NULL,
  expires_at timestamptz NOT NULL, attempts int NOT NULL DEFAULT 0, sent_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (applicant_id, purpose));
ALTER TABLE applications ADD COLUMN applicant_id uuid REFERENCES applicants ON DELETE SET NULL,
  ADD COLUMN withdrawn_at timestamptz;  -- + 'withdrawn' added to the status check
CREATE TABLE admission_portal (          -- single row
  id boolean PRIMARY KEY DEFAULT true CHECK (id), is_open boolean NOT NULL DEFAULT false,
  headline text, intro text, requirements text, contact_email text,
  opens_on date, closes_on date, updated_at timestamptz NOT NULL DEFAULT now());
-- custom_field_definitions: applies_to += 'application'; field_type += 'textarea','checkbox';
--   ADD COLUMN required boolean NOT NULL DEFAULT false, ADD COLUMN program_id uuid NULL (per-program questions)
CREATE TABLE application_answers (
  application_id uuid REFERENCES applications ON DELETE CASCADE,
  definition_id uuid REFERENCES custom_field_definitions ON DELETE CASCADE,
  value text NOT NULL, PRIMARY KEY (application_id, definition_id));
-- announcements: ADD COLUMN audience text NOT NULL DEFAULT 'members' CHECK (audience IN ('members','public'))
CREATE TABLE mailboxes (
  id uuid PRIMARY KEY, address text UNIQUE NOT NULL, display_name text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('personal','shared','system')),
  user_id uuid UNIQUE REFERENCES users ON DELETE CASCADE,          -- personal only
  created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE mailbox_members (mailbox_id uuid REFERENCES mailboxes ON DELETE CASCADE,
  user_id uuid REFERENCES users ON DELETE CASCADE, PRIMARY KEY (mailbox_id, user_id));
CREATE TABLE mail_messages (
  id uuid PRIMARY KEY, mailbox_id uuid NOT NULL REFERENCES mailboxes ON DELETE CASCADE,
  folder text NOT NULL CHECK (folder IN ('inbox','sent','drafts','trash')), previous_folder text,
  from_address text NOT NULL, to_addresses text[] NOT NULL, cc_addresses text[] NOT NULL DEFAULT '{}',
  subject text NOT NULL, body text NOT NULL, thread_id uuid NOT NULL, in_reply_to uuid,
  read_at timestamptz, starred boolean NOT NULL DEFAULT false, sent_by_user_id uuid REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE mail_templates (            -- org-editable automatic emails
  kind text PRIMARY KEY CHECK (kind IN ('application_received','application_under_review',
    'entrance_test_scheduled','application_accepted','application_rejected','lms_welcome')),
  subject text NOT NULL, body text NOT NULL, updated_at timestamptz NOT NULL DEFAULT now());
```

Indexes on `(mailbox_id, folder, created_at DESC)`, `(mailbox_id) WHERE read_at IS NULL AND folder='inbox'`, and `applications (applicant_id)`.

## 5. API

### platform-api (main site)

| Method & path | Purpose |
|---|---|
| `POST /v1/signup` | Existing. Adds an optional `admin.use_fake_email: true`, which ignores `admin.email`, creates a fake mailbox and returns `fake_mailbox {address, password}` once. |
| `POST /v1/fake-mail/mailboxes` | Create a fake inbox directly (rate-limited per IP) → `{address, password}` |
| `POST /v1/fake-mail/auth/login` · `/logout` | Fake inbox session |
| `GET /v1/fake-mail/messages?folder=&q=&unread=&cursor=` | List |
| `GET /v1/fake-mail/messages/{id}` | Read (marks read) |
| `PATCH /v1/fake-mail/messages/{id}` | `{read?, folder?}` (mark unread, trash, restore) |
| `DELETE /v1/fake-mail/messages/{id}` · `DELETE /v1/fake-mail/trash` | Delete forever · empty trash |
| `POST /v1/fake-mail/messages` | Compose / reply (`in_reply_to`), routed through §3.1 |
| `GET /v1/fake-mail/me` | Address, display name, unread count |

### lms-api (organisation host)

| Method & path | Who | Purpose |
|---|---|---|
| `GET /v1/public/admission-portal` | anyone | Portal content, open/closed, programs, form fields, public announcements |
| `PUT /v1/admission-portal` | `admissions.review` + `org.settings.manage` | Edit portal content and dates |
| `GET/POST/PATCH/DELETE /v1/custom-fields?applies_to=application` | existing perms | Form builder (existing endpoints, new `applies_to`) |
| `GET/PUT /v1/mail-templates/{kind}` | `admissions.review` | Edit the automatic emails; `{{applicant_name}}`, `{{program}}`, `{{lms_email}}`, `{{temporary_password}}`, `{{sign_in_url}}`, `{{test_date}}` … |
| `POST /v1/applicant/signup` | anyone | `{display_name, email?, password?, use_fake_email}` → `{applicant_id, email, fake_mailbox?}` |
| `POST /v1/applicant/verify` · `/resend-code` | anyone | 6-digit code |
| `POST /v1/applicant/login` · `/logout` · `/forgot` · `/reset` | anyone | Applicant session |
| `GET /v1/applicant/me` | applicant | Profile + verification state |
| `GET /v1/applicant/applications` · `POST` | applicant (verified) | List mine / submit (program, personal and guardian details, `answers[]`) |
| `GET /v1/applicant/applications/{id}` · `POST …/withdraw` · `POST …/documents` | applicant | Status timeline, withdraw, upload |
| `GET /v1/applications/…` (existing) | `admissions.review` | Also returns `answers`, `applicant` and the `uses_fake_email` flag; filter `?source=portal\|anonymous` |
| `POST /v1/applications/{id}/status` · `/accept` · reject (existing) | `admissions.review` | Now also sends the matching template email; `accept` creates the mailbox, sets `users.email` to the LMS address, sends credentials to the applicant's personal or fake email and a welcome message into the new LMS mailbox |
| `GET /v1/mail/mailboxes` | member | My personal mailbox (created on first call) + shared ones I belong to, with unread counts |
| `GET /v1/mail/mailboxes/{id}/messages?folder=&q=&unread=&cursor=` | member | List |
| `GET /v1/mail/messages/{id}` · `PATCH` · `DELETE` | owner of the copy | Read / `{read, starred, folder}` / delete forever |
| `POST /v1/mail/mailboxes/{id}/messages` | member | Send `{to[], cc[], subject, body, in_reply_to?}` or save a draft (`draft: true`) |
| `PUT /v1/mail/drafts/{id}` · `POST /v1/mail/drafts/{id}/send` | member | Edit and send a draft |
| `DELETE /v1/mail/mailboxes/{id}/trash` | member | Empty trash |
| `GET /v1/mail/unread-count` | member | Shell badge |
| `GET/PUT /v1/mail/shared/{id}/members` | `mail.manage_shared` | Shared mailbox membership |

The anonymous `POST /v1/public/applications` stays, for backwards compatibility and the existing tests, but the new portal only uses accounts. A portal setting `require_account` (default true) controls whether the anonymous endpoint is accepted.

## 6. Frontend (web/)

| Route | Host | Page |
|---|---|---|
| `/signup` | main | Multi-step org signup: organisation (name, slug with live availability, kind, country, timezone, locale, size band, phone) → admin (name, email *or* "Use a fake email", password) → terms/DPA → submit. Shows the fake inbox address and password once if chosen. |
| `/verify-email?token=` | main | Calls `/v1/signup/verify`, then polls `/status` until `active` and links to the new workspace. `MLMS_SIGNUP__VERIFY_URL` points here. |
| `/signup/resend` | main | Resend a lost link |
| `/fake-email-signin` | main | Sign in to a fake inbox, or create one |
| `/fake-email` | main | Fake inbox: folders, list, reader, compose/reply, delete, empty trash, dev banner |
| `/student/fake-email-signin` | any | Redirects to `/fake-email-signin` (the route named in the request) |
| `/apply` | org | **Admission portal:** headline, intro, requirements, dates, open/closed, programs, public announcements, "Create account / Sign in" |
| `/apply/signup` · `/apply/verify` · `/apply/signin` · `/apply/forgot` | org | Applicant account. Signup has the **"Use a fake email"** checkbox and explains what it does. |
| `/apply/dashboard` | org | My applications: status timeline (submitted → under review → entrance test → accepted/rejected/withdrawn), entrance test details, withdraw. On acceptance it says "Your LMS sign-in details were sent to {email}" and links to `/fake-email-signin` when that address is a fake one. |
| `/apply/new` | org | Application form: program, personal and guardian details, custom questions (with required validation), documents |
| `/organization/admissions` | org | Existing queue plus: source/fake badges, form answers, applicant contact, accept/reject with an email preview |
| `/organization/admission-portal` | org | Portal editor (content, dates, open/close), form builder (fields, order, required, per-program), email templates with preview, public announcements |
| `/students/mail` · `/staff/mail` · `/organization/mail` · `/guardian/mail` | org | One shared `components/mail` inbox: mailbox switcher, folders, search, list, reader, compose/reply/reply-all/forward, drafts, star, trash/restore/delete, empty trash, unread badge in the shell nav |

Applicant and fake-mail sessions use their own cookies and route handlers (`/api/applicant-auth/*`, `/api/fake-mail-auth/*`), the same pattern as the existing `/api/auth` and `/api/platform-auth`. `middleware.ts` gains `/apply/dashboard`, `/apply/new` and `/fake-email` protection.

## 7. End-to-end flows (acceptance criteria)

1. **Org signup:** `/signup` with the fake email option → address and password shown → `/fake-email-signin` → the verification email is in the fake inbox → click the link → `/verify-email` → workspace active → owner signs in at the org host.
2. **Portal setup:** owner opens the portal editor, writes content, adds two questions (one required) and a public announcement, and opens admissions → `/apply` shows all of it to an anonymous visitor.
3. **Student signup with fake email:** `/apply/signup` with "Use a fake email" → address and password shown → `/fake-email-signin` → 6-digit code in the inbox → `/apply/verify` → applicant dashboard.
4. **Apply:** fill in the form (the required question is enforced) → status `submitted`; an "application received" email arrives in the fake inbox.
5. **Review:** the admissions officer sees the application with its answers and a "fake email" badge → marks it under review → schedules an entrance test → the applicant's dashboard and fake inbox both reflect each step.
6. **Accept:** → a student user is created with LMS address `{username}@{slug}.mail.modernlms.localhost` and a mailbox → the fake inbox gets "You've been admitted" with the LMS address, temporary password and sign-in URL → the LMS mailbox gets a welcome message from `admissions@`.
7. **First sign-in:** the student signs in at the org host with the LMS address and temporary password → forced password change → `/students/mail` shows the welcome message.
8. **Mail:** the student replies to admissions (it arrives in `admissions@`, visible to officers), mails a classmate (internal), mails their fake address (it arrives in the fake inbox) and mails `someone@example.com` (it arrives in Mailpit). They also star, trash, restore and delete forever, save and send a draft, and empty trash. Unread badges update.
9. **Reject path:** a second applicant is rejected → a rejection email arrives (template text) → no user or mailbox is created.
10. **Isolation:** an applicant token gets 401 on every LMS endpoint; a student can't read `admissions@` or another student's mailbox (404); a fake-mail token can't touch an LMS mailbox; an LMS address in org A can't be read from org B.

## 8. Phases (each ends with tests passing, a commit and a push)

| # | Phase | Backend | Frontend | Tests |
|---|---|---|---|---|
| 1 | **Org signup UI** | `use_fake_email` deferred to phase 2; set the compose `MLMS_SIGNUP__VERIFY_URL` to the web app | `/signup`, `/verify-email`, `/signup/resend`, slug check | vitest for forms and API clients; flow 1 against the stack (real email via Mailpit) |
| 2 | **Fake mail + mail router** | `crates/mailroute`, control migration, `platform-api` fake-mail endpoints, config/guards, existing system mail switched to the router, org signup `use_fake_email` | `/fake-email-signin`, `/fake-email`, `/student/fake-email-signin` redirect | Router unit tests (each route + bounces); `platform-api` e2e (create, sign in, receive signup verification, read/delete/trash/compose); vitest |
| 3 | **Portal + applicant accounts** | Tenant migrations (applicants, codes, portal, answers, field types, public announcements, templates), applicant auth + application endpoints, portal and template endpoints, status emails | `/apply/*`, `/organization/admission-portal` | `lms-api` e2e: signup (real + fake), code expiry/attempts/resend, required answers, withdraw, token isolation, status emails; vitest |
| 4 | **LMS mailboxes** | Mailbox and message migrations, `mail.rs` endpoints, shared mailboxes provisioned for new and existing orgs, `mail.manage_shared`, rate limits, LMS ↔ fake ↔ SMTP routing, bounces | `components/mail` + the four `/…/mail` routes, shell unread badge | `lms-api` e2e for every operation in §3.3, permissions and isolation (flow 10); vitest |
| 5 | **Admission → LMS account flow** | `accept` uses the LMS address and creates the mailbox, sends credentials and welcome mail; reject emails; admissions queue shows answers and badges | Admissions queue upgrades, applicant dashboard acceptance state | `scripts/phase2_portal_e2e.sh` running flows 1–10 against the Docker stack; full `cargo test`, clippy, fmt, vitest, lint, typecheck, build |
| 6 | **Docs** | README (new flows and config), `env.md` (`fake_mail.*`), ORGANIZATION-MANUAL (portal, templates, mail), CHANGELOG, PROGRESS; ADR 0011 "Development fake mail and internal LMS mailboxes" | — | Final full verification run |

### 8.1 Progress

**Phase 1: org signup UI (done 2026-10-24).**

- Built: web `/signup` (three steps, with a live address check), `/verify-email` (confirms once, waits for provisioning, links to sign-in), `/signup/resend`, and an organisation-address field on the sign-in page. These call `/api/signup/*` server routes, which forward to `platform-api`. Backend: new `GET /v1/signup/slug-availability`; `signup.verify_url` now defaults to the web app (`http://localhost:3000/verify-email`), and Compose sets it too.
- Fixed along the way (pre-existing): **signing in to any organisation through the web app under Docker Compose failed** ("No organisation is served at this address"). The web container's server routes reach `lms-api:8080`, which carries no tenant, and the browser's direct calls had no CORS. The fix is a new `lms-api` setting, `http.trust_forwarded_host` (off by default; Compose turns it on). The web app's server routes now send `X-Forwarded-Host: {slug}.{PLATFORM_DOMAIN}`, Compose gives the browser per-organisation API hosts (`NEXT_PUBLIC_API_HOST_TEMPLATE`), and Compose enables CORS for both APIs (`local` only). This is a prerequisite for the per-organisation portal in phase 3.
- Verified: fmt, clippy `-D warnings`, the new tests (3 `tenant::` unit tests, `slug_availability_follows_the_signup_rules`, and `a_trusted_forwarded_host_selects_the_tenant` / `an_untrusted_forwarded_host_is_ignored`), web lint, typecheck, vitest 227/227 (12 new) and `next build`. A live run against the Compose stack built from this branch passed 20/20 checks: pages render; slug check; signup through the web, with the duplicate refused; the Mailpit link points at `/verify-email`; verify works once; the workspace becomes active; the owner signs in through the web app; browser→`lms-api` CORS; a wrong organisation is refused; resend. `scripts/phase1_e2e.sh` still passes 53/53. Full `cargo test --workspace`: 370 passed, 0 failed, across 113 test binaries.

**Phase 2: fake mail and mail routing (done 2026-10-24).**

- Built: `mlms-mail` gained a `LocalDelivery` hook. `Mailer` hands every recipient a local deliverer claims to it instead of SMTP, and a claimed address that fails never falls back to SMTP. The new crate `mlms-fakemail` implements it for `@{fake_mail.domain}`, plus mailbox creation (generated address and password, inside a caller's transaction), timing-safe sign-in, and listing/search/paging, read/unread, trash/restore, delete forever, empty trash and sent copies. The control migration `20261121000001_fake_mail.sql` adds the tables. `platform-api`, `lms-api` and `workers` all route their mailers through it, so existing emails reach fake inboxes unchanged. `platform-api` serves `/v1/fake-mail/*` (status, create, login, me, list/send, read/patch/delete, empty trash), and organisation signup takes `admin.use_fake_email`. Settings live under `fake_mail.*`: active in `local` by default, opt-in elsewhere, refused in production. Web: `/fake-email-signin` (sign in or create), `/fake-email` (built on a reusable `components/mail/MailClient` that the LMS mailboxes will reuse), and `/student/fake-email-signin` redirects there. The httpOnly session cookie is used by a path-allowlisted `/api/fake-mail/proxy/*`, and the signup page has the "Use a fake email" checkbox.
- Deviation from §4's sketch: fake messages have no `thread_id`, only `in_reply_to` (a message in the same mailbox), since threads across separate mailboxes add nothing to a development inbox.
- Verified: fmt, clippy `-D warnings`; unit tests (`mlms-mail` 14, `mlms-fakemail` 4, `mlms-config` 15, `platform-api` 17); e2e `fake_mail.rs` (3 tests: every inbox operation, routing and bounces, isolation, org signup through a fake inbox to a signed-in admin, fully absent when off) plus `signup_verification` and `credentials_delivery`; web lint, typecheck, vitest 233/233 and `next build`. A live run against the Compose stack built from this branch passed 24/24 checks through the web app: redirects, a fake-address signup that never reaches Mailpit, the verification link read in the fake inbox, verify, activation, LMS sign-in with the fake address, internal and outside delivery, a bounce, isolation, proxy allowlist, sign-out. Phase 1's 20 live checks and `phase1_e2e.sh` (53/53) still pass.

**Phase 3: admission portal and applicant accounts (done 2026-10-24).**

- Built: tenant migration `20261122000001_admission_portal.sql` (applicants, codes, portal, form fields, answers, portal announcements, mail templates; applications gain `applicant_id` and the `withdrawn` status). New `lms-api` modules: `applicants.rs` (signup with an own or fake email, 6-digit codes hashed per applicant with 15-minute expiry, 5 attempts and a send limit, sign-in, forgot/reset ending every session through `token_epoch`, and applying, viewing, withdrawing and uploading documents for one's own applications); `portal.rs` (the public portal, settings, form questions, portal announcements); and `admission_mail.rs` (six automatic emails with built-in wording, organisation overrides and placeholders, sent best-effort). `admissions.rs` now refuses anonymous applications while `require_account` is on (the default), shows staff each application's source, fake-email flag and answers, emails the applicant on review, entrance test and rejection, never decides a withdrawn application, and counts `withdrawn` in the funnel. New setting `web.base_url` for links in emails. Web: `/apply` (the portal, replacing the anonymous form), `/apply/signup` (with "Use a fake email"), `/apply/verify`, `/apply/signin`, `/apply/forgot`, `/apply/dashboard` (status timeline, test details, decision notes, documents, withdraw), `/apply/new` (the form, with per-program questions), `/organization/admission-portal` (settings and content, questions, announcements, emails) and admissions-queue upgrades; applicant sessions live in an httpOnly cookie behind `/api/applicant/*` (path-allowlisted proxy).
- Deviations from §4's sketch: the form's questions are their own `admission_form_fields` table rather than `custom_field_definitions`, whose values belong to existing users and their profile permissions; and portal news is its own `portal_announcements` table rather than an `audience` on members' announcements, which carry scopes, read tracking and notifications that a public page doesn't have. Answers copy their question's label, so editing or deleting a question never changes what someone answered.
- Verified: fmt, clippy `-D warnings`; unit tests (`admission_mail` 3, `applicants` 3, `mlms-config` 16); e2e `admission_portal.rs` (3 tests: portal setup, both kinds of signup, codes, token isolation between applicants, members and organisations, required answers, duplicates, review emails including a reworded one, rejection to a fake inbox, withdrawal, closing, reset ending sessions, permissions, the anonymous path when allowed, fake signup unavailable when off), with the existing `applications` and `admissions` suites still passing; web lint, typecheck, vitest 238/238 and `next build`. A live run against the Compose stack built from this branch passed 45/45 checks: an organisation made through the web, the staff editor over CORS, the portal as applicants see it, a fake-email applicant end to end (code, verification, application, custom and status emails in the fake inbox, a document uploaded to RustFS), a real-email applicant through Mailpit, isolation, proxy allowlist, withdraw and sign-out. Phase 1 (20/20) and phase 2 (24/24) live checks and `phase1_e2e.sh` (53/53) still pass.

**Phase 4: LMS mailboxes (done 2026-10-24).**

- Built: tenant migration `20261123000001_mailboxes.sql` (mailboxes and per-mailbox message copies). New crate `mlms-lmsmail`: the `{slug}.mail.{platform_domain}` domain, a `LocalDelivery` that resolves the organisation through the tenant registry and stores the message, and the mailbox and message store (personal mailboxes created on first use or on first delivery to an address only one member can have, shared `admissions@`, send-only `no-reply@`, listing with a starred view, search, paging, read/unread, star, trash/restore, delete, empty trash, drafts, sent copies, send counts). `mlms-mail` now takes several local deliverers and gained `send_to_many`: local recipients each get a stored copy listing every To/Cc, and outside ones get one SMTP message whose headers list everyone but whose envelope carries only them; outcomes come back in the order the sender listed recipients. `platform-api`, `lms-api` and `workers` all route LMS addresses locally, so a fake inbox can write to `admissions@` and automatic emails reach LMS addresses. `lms-api` `mail.rs` adds `/v1/mail/*`: mailboxes, list, read, patch, delete, compose (send or save a draft, sending a draft in place), empty trash, unread count and a directory. It has per-mailbox access checks (personal: the owner only; shared: its permission), a send limit of 100 an hour, and "Undeliverable" notices. Web: `MailClient` gained drafts (they reopen in the composer), Cc, reply-all Cc and a Starred folder; `LmsMailPage` with a mailbox switcher, at `/students/mail`, `/staff/mail`, `/organization/mail` and `/guardian/mail`, with a Mail item in each console's nav.
- Deviation from §3.3/§4: shared-mailbox membership is the permission itself (`mailboxes.permission`), not a `mailbox_members` table plus `mail.manage_shared`, so whoever can review admissions automatically uses `admissions@`; there's nothing separate to keep in step.
- Verified: fmt, clippy `-D warnings`; unit tests (`mlms-mail` 16, `mlms-lmsmail` 5 and `lms-api` `mail::` 2); e2e `lms_mail.rs` (2 tests: delivery to members who haven't opened Mail, bounces as notices, SMTP for outside addresses, every operation, drafts sent in place, reply threading, shared `admissions@` both ways, `no-reply@` refusing, the directory, input validation, isolation between members, mail across organisations and to and from fake inboxes, automatic emails reaching LMS addresses), with `fake_mail` and `admission_portal` still passing; web lint, typecheck, vitest 241/241 and `next build`. A live run against the Compose stack built from this branch passed 23/23 checks (mailboxes, the four console pages, fake inbox → `admissions@` across services, replies to a fake inbox, an outside Cc in Mailpit with full headers, bounce notices, drafts, star, trash). Phases 1–3's live checks (20, 24, 45) and `phase1_e2e.sh` (53) still pass.

## 9. Security and safety notes

- Fake mail is **off outside `local`** by default, refuses to start in `production` unless explicitly overridden, and is labelled on every page. Fake inbox passwords are argon2-hashed, like account passwords.
- Fake mailbox creation, applicant signup, code verification and every login are **rate-limited per IP** with the existing `throttle.rs` machinery, plus the existing login lockout rules.
- Verification and reset codes are stored hashed and are single-use. Applicant and fake-mail tokens have their own audiences and can't be replayed against LMS endpoints.
- A sender can only send *as* a mailbox they own or are a member of; `from` is always set server-side.
- Mail bodies are plain text, rendered with React text nodes (never `dangerouslySetInnerHTML`).
- External SMTP sending is rate-limited per user and per org. In local it only ever reaches Mailpit.
- Every admissions decision and shared-mailbox membership change is audited, as now. Mail contents are not written to the audit log.

## 10. Out of scope (follow-ups)

Attachments in LMS and fake mail; HTML email; real inbound mail from the internet (MX/SES receiving); a platform-wide applicant account or school directory; payment of application fees; per-program intake quotas; mail retention policies and quotas; custom-domain mail addresses.

## 11. Review decisions (2026-10-24)

1. **Address format:** a separate mail subdomain, `{username}@{slug}.mail.modernlms.localhost`.
2. **Existing users' mailboxes:** created the first time they open Mail. No back-fill.
3. **Org signup fake email:** offered for the organisation admin too.
4. **Anonymous applications:** the old `/v1/public/applications` path stays, behind `require_account`, which defaults to `true` (anonymous submissions are refused until an org turns it off).
