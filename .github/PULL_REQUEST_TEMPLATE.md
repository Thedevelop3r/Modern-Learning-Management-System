## What and why

<!-- What does this change, and why is it needed? -->

Closes #

## How I tested it

<!-- The commands you ran and what you checked by hand. -->

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (if the backend changed)
- [ ] `npm run lint`, `npm run typecheck`, `npm test`, `npm run build` (if the web app changed)
- [ ] Tried it in the browser against the running stack (if behaviour changed)

## Checklist

- [ ] One focused change
- [ ] Tests added or updated for new behaviour
- [ ] Docs updated (`docs-site/`, `env.md`) where needed
- [ ] A line added under **Unreleased** in `CHANGELOG.md`, if users will notice
- [ ] New schema changes are in a new migration
- [ ] No secrets, real credentials or personal data
- [ ] Screenshots attached for UI changes (light and dark mode)
