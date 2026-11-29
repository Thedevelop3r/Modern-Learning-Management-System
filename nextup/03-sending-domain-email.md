<div align="center">

# 03 · Sending-domain email, finished

![area](https://img.shields.io/badge/area-lms--api%20%2B%20provisioner-6366F1) ![size](https://img.shields.io/badge/size-M-F59E0B) ![needs](https://img.shields.io/badge/needs-Amazon%20SES-EF4444)

</div>

## Why

A school can verify its own domain (`hps.edu.pk`) so mail comes from it
rather than the platform. The verification flow is built. Three things are
not:

1. **Only sign-in emails use the school's address.** Announcements,
   attendance alerts, leave decisions and admission emails still come from
   the platform.
2. **A verified domain is never checked again.** If the school deletes its
   DKIM records, mail keeps going out "from" a domain that no longer
   authorises it, and it starts landing in spam.
3. **The SES path has never run against real SES** (see guide 08).

## What exists today

| Piece | Where |
|---|---|
| Add / verify / remove a sending domain | `backend/bins/lms-api/src/mail_domains.rs` (`/v1/mail-domain`, `/v1/mail-domain/verify`) |
| SES v2 client (create identity with Easy DKIM, read status) | `backend/crates/mail/src/ses.rs` |
| Fallback when SES isn't configured | the scaffold TXT token in `mail_domains.rs` |
| The one place a verified domain is used | `sending_address()` in `backend/bins/lms-api/src/credentials.rs` |
| A recheck loop to copy | `Provisioner::recheck_domains()` in `backend/bins/provisioner/src/lib.rs` (custom domains) |
| Outgoing mail | `mlms_mail::Mailer` (`backend/crates/mail/`) |

## Plan

### 1. One sender lookup for every email

1. Move `sending_address()` out of `credentials.rs` into a shared helper, for
   example `lms-api/src/mail_sender.rs`:

   ```rust
   /// The From address for mail this organisation sends: `no-reply@{its
   /// verified domain}`, or `None` to use the platform default.
   pub(crate) async fn sending_address(state: &AppState, tenant: &Tenant) -> Option<String>
   ```

2. Cache it per tenant for a minute or so. It's read on every email. The
   tenancy crate has an `ExpiringCache` you can copy the idea from
   (`crates/tenancy/src/cache.rs`).
3. Use it at every send site. Find them with:

   ```bash
   rg "mailer\.send|Mailer::send|\.send_email\(" backend/bins
   ```

   That covers announcements, leave requests, attendance, admissions
   (`admission_mail.rs`) and the reminder jobs in `bins/workers`.

### 2. Recheck verified domains

1. Add `last_checked_at timestamptz` to `mail_domains` with a **new**
   control migration (`backend/migrations/control/`). Never edit an applied
   migration.
2. Add `recheck_mail_domains()` next to `recheck_domains()` in the
   provisioner. Pick rows that are `verified`, or were verified and are now
   `misconfigured`, and that weren't checked within the interval. Re-run the
   same check as `/v1/mail-domain/verify`: SES `GetEmailIdentity` when
   configured, DNS otherwise.
3. On failure, set the status to `misconfigured`. `sending_address()` then
   stops using the domain, and mail falls back to the platform address.
   Email the organisation's owners once, saying which record is missing.
4. Reuse the existing `domains.recheck_interval_secs` setting, or add a
   `mail_domains` one if the cadence should differ.

### 3. Show it in the web app

The sending-domain screen (`web/src/app/organization/settings`) should
show `misconfigured`, with the record that failed and a **Check again**
button.

## Tests

- [ ] Integration (`backend/bins/lms-api/tests/it/mail_domains.rs`): with a verified domain, an announcement email's From is `no-reply@{domain}`; with none, it's the platform default
- [ ] Integration: a provisioner recheck that fails flips the domain to `misconfigured`, and the next email falls back to the platform address
- [ ] Unit: the sender cache expires
- [ ] Use the in-memory `Mailer` outbox (`Mailer::memory()`) to read the From address. No network in tests.

## Done when

- [ ] Every email an organisation sends uses its verified domain when it has one
- [ ] A domain whose records disappear is caught within one recheck interval, and its owners are told
- [ ] `docs-site/enterprise-docs/domains-and-email.md` describes the recheck and the fallback
- [ ] fmt, clippy and the full test suite pass
