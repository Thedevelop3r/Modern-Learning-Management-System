<div align="center">

# 08 · Verify the cloud integrations against real accounts

![area](https://img.shields.io/badge/area-ops-6366F1) ![size](https://img.shields.io/badge/size-S-22C55E) ![needs](https://img.shields.io/badge/needs-AWS%20%2B%20Firebase%20%2B%20Apple-EF4444)

</div>

## Why

Four integrations are written and unit-tested (request signing, payload
shapes), but **none has ever talked to the real service**: no development
machine has had the credentials. Each falls back to a log-only or scaffold
mode when unconfigured, which is why everything works locally. Before a
real school relies on one, someone has to run it for real once.

> [!WARNING]
> Use a **separate, throwaway** AWS account, Firebase project and Apple key
> for this. Never paste credentials into an issue, a PR, a commit or a test
> file. Pass them as environment variables in your own shell only.

## The four integrations

| Integration | Code | Settings (env) | What "verified" means |
|---|---|---|---|
| **Amazon SES** (sending-domain identities, Easy DKIM) | `backend/crates/mail/src/ses.rs`, used by `lms-api/src/mail_domains.rs` | `MLMS_SES__*` (see `SesSettings`) | Adding a domain returns three real DKIM CNAMEs; after publishing them, verify reports `verified` |
| **AWS KMS** (per-tenant bucket keys) | `backend/crates/storage/src/kms.rs`, called by the provisioner | `MLMS_KMS__*` (see `KmsSettings`) | Provisioning creates a key and alias, and the tenant's bucket shows SSE-KMS with that key |
| **FCM** (Android and web push) | `backend/crates/push/src/fcm.rs` | `MLMS_PUSH__FCM_PROJECT_ID`, `..._CLIENT_EMAIL`, `..._PRIVATE_KEY` | A push reaches a real browser (needs guide 01) |
| **APNs** (iOS) | `backend/crates/push/src/apns.rs` | `MLMS_PUSH__APNS_*` | A push reaches a test device. Low priority: there is no iOS app any more |

Exact field names are in `backend/crates/config/src/lib.rs`, and every
variable is in `env.md`.

## Plan

For each integration:

1. **Read the module's doc comment first.** Each one lists what it has never
   exercised. That's your checklist.
2. Export the credentials in your shell, then start the stack:
   `docker compose up -d --build`. Compose
   passes `MLMS_*` variables through only if they are listed under the
   service's `environment:`. Add any that aren't, using the `${VAR:-}` form,
   so the default stays empty.
3. Drive the feature through the web app, or with `curl` (README, "Try the
   tenancy flow").
4. Fix what breaks. A real service tends to disagree with docs on details:
   header casing, region endpoints, error shapes.
5. **Update the doc comment** to say what you verified, on what date, and
   against which region or API version, replacing "never exercised".
6. Record the result in the root `PROGRESS.md`.

### Extra checks for SES

- Production access: a new SES account is in the sandbox and can only send
  to verified addresses. Note that in `docs-site/deployment-docs/configuration.md`.
- Bounces and complaints: decide whether to handle SNS notifications now, or
  write it up as a follow-up guide.

### Extra checks for KMS

- Confirm an existing tenant (one created before KMS was configured) is left
  alone. Changing bucket default encryption doesn't touch existing objects.
- Confirm deleting a tenant schedules key deletion, or document that it
  doesn't.

## Done when

- [ ] SES and KMS each have a dated "verified against real AWS" note in their module docs
- [ ] FCM is verified together with guide 01
- [ ] Any fixes come with unit tests for the behaviour you found (for example, a new error shape)
- [ ] No credential appears anywhere in the repository (`git grep` for the key id before you push)
