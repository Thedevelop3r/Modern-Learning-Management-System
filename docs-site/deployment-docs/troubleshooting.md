---
sidebar_position: 10
title: Troubleshooting the local stack
---

# Troubleshooting the local stack

Fixes for the problems people hit most often when running the whole system with:

```sh
docker compose up -d --build
```

Start with these two commands. They answer most questions:

```sh
docker compose ps -a              # what is running, and what has exited
docker compose logs -f <service>  # for example: migrator, lms-api, platform-api
```

`migrator` and `piston-setup` are one-shot jobs. Seeing them as `Exited (0)` is normal. Any other exit code is an error: read that service's logs.

## A port is already in use

**Symptom:** `up` stops with an error such as `Bind for 0.0.0.0:5432 failed: port is already allocated`, or `ports are not available`.

Something on your machine already uses that port. The usual causes are a Postgres or Redis installed on the host, or another Docker project.

**1. Find what is using it**

```sh
# Windows (PowerShell or cmd)
netstat -ano | findstr :5432

# macOS and Linux
lsof -i :5432
```

Stop that program or container if you don't need it while you work, and run `up` again.

**2. Or move the port, for the dependencies only**

The stack publishes these ports on your machine:

| Port | Service | Safe to move? |
|---|---|---|
| `3000` | web app | No |
| `8080`, `8081`, `8090` | lms-api, platform-api, media-sfu | No |
| UDP `50000` | media-sfu media | No |
| `5432`, `6432` | Postgres, PgBouncer | Yes |
| `6379` | Valkey | Yes |
| `4222`, `8222` | NATS | Yes |
| `9000`, `9001` | RustFS (S3 API, console) | Not `9000`: download links use it. `9001` is safe. |
| `8025`, `1025` | Mailpit (inbox, SMTP) | Yes |
| `3478`, UDP `49160–49200` | coturn | Yes, but live classes through TURN stop working |

The containers talk to each other by service name inside the Compose network, so moving a dependency's published port doesn't break the stack. Only tools on your machine that connect to it, such as `psql` or the Mailpit page, need the new port. The ports marked "No" are built into the web app and the URLs the browser opens, so free those instead.

To move one, create `compose.override.yaml` in the repository root. Compose picks it up automatically. Use `!override` so the new list replaces the old one. Without it, Compose adds your port next to the original, and the clash stays.

```yaml
# compose.override.yaml: local only, don't commit it
services:
  postgres:
    ports: !override
      - "15432:5432"
  mailpit:
    ports: !override
      - "18025:8025"
      - "1025:1025"
```

`!override` needs Docker Compose 2.24 or newer (`docker compose version`). Check the result with `docker compose config --quiet`.

**On Windows:** Windows reserves some port ranges for Hyper-V and WSL, and they change after reboots. If the error says `An attempt was made to access a socket in a way forbidden by its access permissions` and `netstat` shows nothing using the port, look at the reserved ranges:

```powershell
netsh interface ipv4 show excludedportrange protocol=tcp
netsh interface ipv4 show excludedportrange protocol=udp
```

coturn's UDP range `49160–49200` sits inside Windows' dynamic port range and is the most likely to be caught. Restarting Windows often frees it. If it doesn't, move coturn's ports as shown above.

## Builds fail or the machine runs out of memory

**Symptom:** `up --build` fails partway through the Rust build with `signal: 9, SIGKILL`, exit code `137`, or `could not compile … (signal: 9)`. Or Docker becomes unresponsive.

The first build compiles six Rust services in release mode, plus the web app. That needs much more memory than running them. Docker Desktop's default limit is often too low.

- **Windows (WSL 2 backend):** Docker's memory comes from WSL. Create or edit `%UserProfile%\.wslconfig`:

  ```ini
  [wsl2]
  memory=8GB
  ```

  Then run `wsl --shutdown` and start Docker Desktop again.
- **Windows (Hyper-V backend) and macOS:** Docker Desktop → **Settings** → **Resources** → raise **Memory**, then **Apply & restart**.
- **Linux:** Docker uses the host's memory directly. Close other heavy programs, or add swap.

8 GB is a reasonable starting point. Then run `docker compose up -d --build` again. Finished build steps are cached, so it carries on from where it stopped.

**Builds are very slow on Windows.** Keep the repository on the Linux filesystem inside WSL (for example `~/src/modern-lms`), not on `C:\`. Builds that read files across the Windows–WSL boundary are much slower.

**Not enough disk space.** Build caches grow over time. `docker system df` shows how much Docker uses. `docker builder prune` frees build cache without touching your data volumes.

## Migrations fail

On `up`, the `migrator` service migrates the control database and exits. `lms-api`, `platform-api`, `provisioner` and `workers` wait for it to finish successfully. **If it fails, they never start**, and the web app can't reach the backend.

```sh
docker compose ps -a migrator     # Exited (1) means it failed
docker compose logs migrator      # the reason
```

**`migration … was previously applied but has been modified`**

Your database was migrated from `.sql` files with different line endings, usually a checkout made on Windows before `.gitattributes` pinned them to LF. The checksums no longer match.

Get LF endings back, then [reset all data](#reset-all-data). Either clone the repository again, or, **if you have no uncommitted changes** (this discards them), rewrite every file from Git:

```sh
git rm -r --cached -q .
git reset --hard
```

Never edit an applied migration to make it pass.

**`connection refused` or `password authentication failed`**

- If you changed `POSTGRES_USER` or `POSTGRES_PASSWORD` in `infra/docker/.env` after the first start, the existing `postgres-data` volume still has the old credentials. Postgres only reads them when it creates an empty database. Change them back, or [reset all data](#reset-all-data).

**Tenant databases are behind**

`up` migrates only the control database. After pulling schema changes, also upgrade every organisation's database:

```sh
docker compose run --rm migrator tenants
```

Errors such as `relation … does not exist` from `lms-api`, inside one organisation, usually mean this step was skipped.

**Shell scripts fail with `bad interpreter` or `$'\r': command not found`**

Same cause as the checksum error: the script was checked out with CRLF line endings. Get LF endings back as above.

## I can't find an email

There are two separate places email can land. Neither one sends real mail.

| You signed up with… | Read the email at |
|---|---|
| Any normal-looking address, for example `sara@hps.edu.pk` | **Mailpit**, http://localhost:8025. Every email the stack sends over SMTP lands here. |
| **"Use a fake email"**, an address ending in `@fakemail.localhost` | **The fake inbox**, http://localhost:3000/fake-email-signin, signed in with the address and password shown once when it was created |

If the email isn't where you expect:

- **Mailpit is empty.** Check that `mailpit` is running in `docker compose ps`, and look at the sending service's logs: `platform-api` for signup confirmations, `lms-api` for everything inside an organisation, `workers` for reminders.
- **You lost a fake inbox's password.** It is shown only once. Create a new fake address and sign up again.
- **The fake inbox signed you out.** Fake inbox sessions last 8 hours and don't refresh (`MLMS_FAKE_MAIL__SESSION_TTL_SECS`). Sign in again.
- **The confirmation link spins forever.** After confirming, the link waits while `provisioner` creates the organisation's database and bucket. If it never finishes, read `docker compose logs provisioner`.

## Other common problems

| Problem | Fix |
|---|---|
| A file download or video link fails | Download links point at `rustfs:9000`, a name only the Compose network knows. Add `127.0.0.1 rustfs` to your hosts file: `/etc/hosts` on macOS and Linux, `C:\Windows\System32\drivers\etc\hosts` on Windows (edit as administrator). |
| `{slug}.modernlms.localhost` doesn't resolve | Chrome, Edge and Firefox send every `*.localhost` name to your own machine. Some other tools don't. Add a hosts entry for the organisation, for example `127.0.0.1 hps.modernlms.localhost`. |
| The app doesn't work from a phone or another computer | The local stack is built for a browser on the same machine: the web app calls the APIs at `localhost`, and the SFU tells browsers to send video to `127.0.0.1` (`SFU_ANNOUNCE_IP`). Use a browser on the machine running Docker. |
| The live-class code editor says the code runner is unreachable | `piston-setup` installs the languages on `up`. Check `docker compose logs piston-setup`, then run it again with `docker compose run --rm piston-setup`. |
| A change to `NEXT_PUBLIC_*` settings has no effect | These are built into the web app's browser code. Rebuild it: `docker compose up -d --build web`. |
| Can't sign in to the platform console | The first platform account is `mlmsadmin` / `mlmspassword`, created only when no platform account exists yet. Changing `PLATFORM_BOOTSTRAP_*` later doesn't change an existing account. |

## Reset all data

This deletes **everything** the local stack has stored: every organisation, account and upload, the message streams, and the code runner's installed languages.

```sh
docker compose down -v
docker compose up -d --build
```

`-v` removes the named volumes: `postgres-data`, `valkey-data`, `nats-data`, `rustfs-data` and `piston-packages`. `piston-setup` reinstalls the languages on the next `up`, which takes a few minutes the first time.

Reset everything together rather than one volume at a time. Organisations live both in Postgres and in their RustFS buckets, so deleting only one of them leaves the other side pointing at things that no longer exist.

To load the demo school again afterwards:

```sh
python scripts/seed_demo.py
```

## Still stuck?

Search the [issues](https://github.com/Thedevelop3r/Modern-Learning-Management-System/issues). If no one has reported it, open a bug report with the output of `docker compose ps -a`, the logs of the failing service (remove any passwords or tokens), your operating system and `docker compose version`. If you found the fix yourself, please add it to this page.
