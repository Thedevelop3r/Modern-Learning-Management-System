<div align="center">

# Next up

**Build guides for the open work in Modern LMS**

![open items](https://img.shields.io/badge/open%20items-12-6366F1)
![status](https://img.shields.io/badge/status-contributions%20welcome-22C55E)
![stack](https://img.shields.io/badge/stack-Rust%20%2B%20Next.js-0EA5E9)

</div>

Each file below is one piece of work that is **not built yet**. It explains
what to build, where it plugs into the code, a step-by-step plan, how to
test it, and when it counts as done. Pick one, read
[CONTRIBUTING.md](../CONTRIBUTING.md), and open an issue saying you're on it
so two people don't build the same thing.

> [!NOTE]
> File paths and names in these guides match the code as of **2026-11-29**.
> If something has moved, trust the code, and update the guide in your pull
> request.

## The list

| # | Guide | Area | Size | Needs outside accounts? |
|:-:|---|---|:-:|:-:|
| 01 | [Browser push notifications](01-browser-push-notifications.md) | web + lms-api | <kbd>M</kbd> | Firebase (free) |
| 02 | [Keep users signed in across page reloads](02-session-restore-on-reload.md) | web | <kbd>S</kbd> | — |
| 03 | [Sending-domain email, finished](03-sending-domain-email.md) | lms-api + provisioner | <kbd>M</kbd> | Amazon SES |
| 04 | [Live-class recording and video transcoding](04-recording-and-video.md) | media-sfu + workers | <kbd>L</kbd> | — |
| 05 | [SFU robustness and scale](05-sfu-robustness.md) | media-sfu | <kbd>L</kbd> | — |
| 06 | [Browser end-to-end tests and device QA](06-e2e-tests-and-device-qa.md) | web + infra | <kbd>M</kbd> | — |
| 07 | [More report card and transcript languages](07-report-card-locales.md) | lms-api | <kbd>S</kbd>–<kbd>M</kbd> | — |
| 08 | [Verify the cloud integrations against real accounts](08-verify-cloud-integrations.md) | ops | <kbd>S</kbd> | AWS, Firebase, Apple |
| 09 | [An in-house S3 client](09-in-house-s3-client.md) | crates/storage | <kbd>M</kbd> | — |
| 10 | [In-house JWT signing](10-in-house-jwt.md) | crates/auth, live, push | <kbd>M</kbd> | — |
| 11 | [Redis pub/sub instead of NATS](11-redis-instead-of-nats.md) | crates/tenancy + infra | <kbd>M</kbd> | — |
| 12 | [Smaller dependency cleanups](12-dependency-cleanups.md) | backend + web | <kbd>S</kbd> each | — |

<sub>Sizes are rough: **S** is about a day, **M** a few days, **L** a week or more.</sub>

## Already done (don't pick these up)

These were on older lists but are built now:

- Repeating meetings, editing who is invited, guardian search, and meeting and class reminders (`meetings.rs`, `bins/workers`)
- A cached, scheduled migrations dashboard that tells "unreachable" apart from "never provisioned" (`platform-api/src/migrations.rs`)
- Live-class join and leave metering (`live_participation`, `usage.rs`)
- Video upload transcoding to HLS, behind `transcode.ffmpeg_path` (`bins/workers`). Guide 04 covers shipping and verifying it.
- VP8 PictureID rewriting on layer switches, and multi-core room sharding (`bins/media-sfu`)
- Dropped for good: billing, plans and quotas (everything is free), and the Flutter app (the web app is the only client)

## How every guide is laid out

<table>
<tr><td><b>Why</b></td><td>The problem, in one paragraph</td></tr>
<tr><td><b>What exists today</b></td><td>The code you'll build on, with paths</td></tr>
<tr><td><b>Plan</b></td><td>Numbered steps, in the order to do them</td></tr>
<tr><td><b>Tests</b></td><td>What must be covered before review</td></tr>
<tr><td><b>Done when</b></td><td>A checklist the reviewer will use</td></tr>
</table>
