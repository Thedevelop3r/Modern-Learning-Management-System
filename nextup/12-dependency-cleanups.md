<div align="center">

# 12 · Smaller dependency cleanups

![area](https://img.shields.io/badge/area-backend%20%2B%20web-6366F1) ![size](https://img.shields.io/badge/size-S%20each-22C55E)

</div>

## Why

The 2026-11-16 dependency audit found a handful of small wins besides the
big ones (guides 09, 10 and 11). Each is a separate, small PR. `printpdf`
**stays**: that was decided, so don't replace it.

> [!TIP]
> In every PR, paste the before and after of
> `cargo tree -p lms-api --prefix none | sort -u | wc -l` (backend), or the
> `npm run build` route table (web).

## The list

<details>
<summary><b>12a · Replace <code>figment</code> with environment variables and serde</b> (5 crates)</summary>

- **Where:** `backend/crates/config/src/lib.rs`. `Settings::load()` layers
  `MLMS_*` env vars over `Settings::defaults()`, with `__` as the nesting
  separator.
- **Plan:** collect every `MLMS_` variable, split each key on `__`,
  lower-case it, build a `serde_json::Value` tree over the serialised
  defaults, and deserialise. Keep error messages naming the bad key.
- **Tests:** the existing config tests use `figment::Jail` to set env vars.
  Replace it with a small helper that sets and restores variables under a
  global mutex, since tests run in parallel. Every existing case must still
  pass, especially the nested overrides and the production validation.

</details>

<details>
<summary><b>12b · Line up duplicate crate versions</b></summary>

- `reqwest` 0.12 (ours) and 0.13 (from testcontainers): move ours to 0.13,
  which also lines up `tower-http` 0.6 and 0.7.
- Check `cargo tree -d` after guides 09–11 land. Most remaining duplicates
  come from `aws-sdk-s3`, `jsonwebtoken` and `async-nats`.

</details>

<details>
<summary><b>12c · Optional: a small DNS query instead of <code>hickory-resolver</code></b> (5 crates)</summary>

- **Where:** custom-domain and sending-domain verification (`crates/domains`,
  `lms-api/src/mail_domains.rs`) only need TXT and CNAME lookups.
- **Plan:** a ~150-line UDP DNS client, with TCP fallback on truncation, that
  asks the system resolver from `/etc/resolv.conf`. Only worth it if the
  reviewer agrees. DNS has corner cases, and hickory handles them.
- **Tests:** parse captured real responses; send a query to a fake UDP
  server in-process.

</details>

<details>
<summary><b>12d · Optional: drop <code>image</code></b> (9 crates)</summary>

- **Where:** the only use is turning the certificate QR code into a PNG for
  the PDF (`certificates.rs`, `report_cards.rs`).
- **Plan:** draw the QR modules as filled rectangles directly with
  `printpdf`'s drawing operations, from the `qrcode` crate's module matrix.
  This keeps `printpdf` and removes only `image`.
- **Tests:** the generated PDF still contains the QR (check that the
  drawing ops exist), and a phone scans it (manual).

</details>

<details>
<summary><b>12e · Web: align <code>eslint-config-next</code> with Next.js</b></summary>

- `eslint-config-next` is 16.4 while `next` is 15.5. Pin it to the 15.x
  line that matches, or upgrade Next.js deliberately in its own PR.
- **Check:** `npm run lint` produces the same results, with no new
  warnings hidden.

</details>

<details>
<summary><b>12f · Web, optional: local MUI icons</b></summary>

- The app uses 123 distinct icons from `@mui/icons-material`. Copying them
  into `web/src/components/icons/` via `createSvgIcon` speeds up install
  and dev compiles. The production bundle barely changes, because imports
  are already per-icon.
- Only do this if dev-server start-up is a real complaint.

</details>

## Done when (for each item)

- [ ] The dependency is gone from `Cargo.lock` or `package-lock.json`
- [ ] Behaviour is unchanged: all existing tests pass
- [ ] The crate count or bundle change is in the PR description
