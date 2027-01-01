# Contributing to Modern LMS

Thank you for helping. Modern LMS is free and open source, and
contributions of every kind are welcome: code, documentation, translations,
testing and bug reports.

This guide explains how to take part. Please read it before opening a pull
request; it saves time for you and for reviewers.

**Contents**

1. [Code of Conduct](#1-code-of-conduct)
2. [Ways to contribute](#2-ways-to-contribute)
3. [Before you start](#3-before-you-start)
4. [Set up your environment](#4-set-up-your-environment)
5. [Make your change](#5-make-your-change)
6. [Coding standards](#6-coding-standards)
7. [Commit messages](#7-commit-messages)
8. [Checks to run](#8-checks-to-run)
9. [Open a pull request](#9-open-a-pull-request)
10. [Review and merging](#10-review-and-merging)
11. [What will not be accepted](#11-what-will-not-be-accepted)
12. [Security issues](#12-security-issues)
13. [License](#13-license)

---

## 1. Code of Conduct

Everyone taking part in this project is expected to follow the
[Code of Conduct](CODE_OF_CONDUCT.md). Be kind, be patient, and assume good
intent.

## 2. Ways to contribute

| You want to… | Do this |
|---|---|
| Report a bug | Open an issue with steps to reproduce, what you expected, and what happened. Logs and screenshots help. |
| Suggest a feature | Open an issue describing the problem it solves. Agree on the approach before writing code. |
| Build something | Pick a guide from [nextup/](nextup/README.md), or an issue labelled `good first issue` or `help wanted`. |
| Improve the docs | Fix it directly in a pull request. Small doc fixes don't need an issue first. |
| Translate | Open an issue saying which language, so the work isn't duplicated. |
| Test | Try the app, and report what is confusing or broken. |

## 3. Before you start

1. **Look for an existing issue** about the same thing.
2. **Comment on the issue** to say you are working on it, so two people
   don't build the same thing. If you stop, say so, so someone else can
   pick it up.
3. **For anything bigger than a small fix, agree on the approach first** in
   the issue. A short plan in a comment is enough.

## 4. Set up your environment

1. Fork the repository and clone your fork.
2. Start the whole system:

   ```sh
   docker compose up -d --build
   python scripts/seed_demo.py     # optional: a demo school with sample data
   ```

3. Follow the [development guide](docs/development.md) to run the backend
   or the web app outside Docker while you work on them.

## 5. Make your change

- **Branch from an up-to-date `main`.** Name the branch after the work, in
  lowercase with hyphens: `fix-reload-sign-in`, `browser-push`,
  `docs-admissions-guide`.
- **Keep one change per pull request.** A bug fix and an unrelated
  refactor are two pull requests.
- **Keep it small.** Past about 800 changed lines, consider splitting the
  work into steps that each make sense on their own.
- **Follow the existing patterns.** The guides for adding a
  [backend endpoint](docs-site/backend-docs/adding-an-endpoint.md) and a
  [frontend feature](docs-site/frontend-docs/adding-a-feature.md) show how
  things are done here.
- **Add tests for new behaviour:**
  - backend: an integration test per endpoint in
    `backend/bins/lms-api/tests/it/` (or the matching service's tests);
  - web app: a Vitest test per API module in `web/src/lib/api/`, and a
    component test for non-trivial UI.
- **Update the docs in the same pull request:** `docs-site/`, `env.md` for
  new settings, and a line under **Unreleased** in
  [CHANGELOG.md](CHANGELOG.md) for anything a user would notice.
- **Database changes go in a new migration.** Never edit a migration that
  already exists; its checksum is recorded in every database that ran it.
  Write migrations to be backward compatible (add first, remove later).

## 6. Coding standards

**Rust (`backend/`)**

- Format with `cargo fmt`. Code must pass `cargo clippy -D warnings`.
- No `unsafe` code (the workspace forbids it).
- No `unwrap()` outside tests (clippy rejects it). Return an error instead.
- Every new endpoint checks permissions on the server.
- Every query that touches organisation data goes through that
  organisation's own database pool.

**TypeScript (`web/`)**

- Code must pass `npm run lint` and `npm run typecheck` (strict mode).
- Use MUI and the existing components in `src/components/ui/`. No second
  styling system.
- Server data goes through TanStack Query and the typed client in
  `src/lib/api/`.
- Never store tokens in `localStorage`. Access tokens stay in memory;
  refresh tokens stay in HTTP-only cookies set by the web server's own
  routes.

**Everywhere**

- Write comments that explain *why*, not *what*.
- Keep user-facing text short and clear.
- UI changes must work in light and dark mode, and on a phone-sized
  screen.
- Avoid new dependencies. If you need one, explain why in the pull
  request. The project prefers a small piece of in-house code to a large
  dependency for a small job.

## 7. Commit messages

Write commit messages like the ones already in the history:

```
Fix sign-in never leaving the sign-in page over plain http

Session cookies were marked Secure whenever NODE_ENV was production, so
browsers dropped them over plain HTTP. They are now Secure only when the
request arrived over HTTPS.
```

- **Subject line:** imperative mood ("Add", "Fix", "Remove", not "Added"
  or "Fixes"), about 72 characters at most, no full stop at the end.
- **Body:** explain *why* the change was made, when that isn't obvious
  from the subject. Wrap at about 72 characters.
- **One logical change per commit.** Don't mix formatting changes with real
  changes.
- **You are the author of your commits.** Do not add AI-tool attribution,
  "generated by" lines, or co-author trailers for tools to commits, pull
  requests or code comments. Co-author trailers are for people only.

## 8. Checks to run

There is no hosted CI. **Run these yourself before opening a pull
request.** Reviewers run them too, and a pull request that fails them
will not be merged.

You can run every check in one command with `scripts/check.sh` (or pass
`--backend` / `--web` to check only one side):

```sh
./scripts/check.sh
./scripts/check.sh --backend
./scripts/check.sh --web
```

You can also enable the optional pre-commit hook to check Rust formatting
and ESLint on staged files before each commit:

```sh
git config core.hooksPath scripts/hooks
```

Or run the commands individually:

```sh
# backend/ (the tests need Docker running)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# web/
npm run lint
npm run typecheck
npm test
npm run build

# repository root, if you changed anything under infra/ or compose.yaml
docker compose config --quiet
```

If you changed how the app behaves, also try it in the browser against the
running stack.

## 9. Open a pull request

1. Rebase your branch on the latest `main`, and make sure the checks pass.
2. Push the branch to your fork and open a pull request against `main`.
3. Fill in the pull request template:
   - **What** changed, and **why**.
   - **How you tested it:** the commands you ran and what you checked by
     hand.
   - The issue or `nextup/` guide it closes (`Closes #123`).
   - **Screenshots** for any UI change, in light and dark mode.
4. Keep the pull request as a draft until it is ready for review.

## 10. Review and merging

- A maintainer reviews every pull request. Expect questions and requests
  for changes; that is normal, and not a judgement of your work.
- Reply to each review comment, either with a change or an explanation.
- Push follow-up commits while the review is ongoing. Don't force-push
  during review unless you're asked to, so reviewers can see what changed.
- Only maintainers merge. Pull requests are merged into `main` once they
  are approved and the checks pass.
- If a pull request goes quiet for 30 days, it may be closed. You can
  always reopen it.

## 11. What will not be accepted

- Edits to migrations that already exist.
- Secrets, real credentials or personal data anywhere in the repository,
  including test data and screenshots.
- Paid features, plans, quotas or billing. Modern LMS is free.
- Native mobile or desktop clients. The web app is the only client
  ([ADR 0011](docs/adr/0011-nextjs-web-client.md)).
- Hand-written cryptography.
- Large reformatting mixed with real changes.
- New heavy dependencies without a clear reason.
- Code you don't have the right to contribute.

## 12. Security issues

**Do not open a public issue for a security problem.** Report it privately,
as described in [SECURITY.md](SECURITY.md).

## 13. License

By contributing, you agree that your contribution is released under the
project's [MIT License](LICENSE).
