---
sidebar_position: 7
title: Live classes & meetings
---

# Live classes & meetings

See [Architecture → Live classes](/architecture/live-classes) for how `lms-api` (authorization, scheduling) and `media-sfu` (media routing) divide responsibilities — every "join" endpoint below returns a room token and the signalling URL/ICE servers to connect to `media-sfu` with, it never serves media itself.

## Base room join (`live.rs`)

| Method | Path | Description |
|---|---|---|
| POST | `/v1/live/rooms/{room}/join` | Ready to connect |

## Scheduled sessions (`live_sessions.rs`)

| Method | Path | Description |
|---|---|---|
| POST | `/v1/sections/{id}/live-sessions` | Scheduled |
| GET | `/v1/sections/{id}/live-sessions` | Ordered by start time |
| GET | `/v1/live-sessions/{id}` | OK |
| PATCH | `/v1/live-sessions/{id}` | Updated |
| DELETE | `/v1/live-sessions/{id}` | Cancelled |
| GET | `/v1/me/live-sessions` | Ordered by start time |
| POST | `/v1/live-sessions/{id}/join` | Ready to connect (or `202` "waiting in the lobby") |
| GET | `/v1/live-sessions/{id}/cohosts` | OK |
| POST | `/v1/live-sessions/{id}/cohosts` | Added |
| DELETE | `/v1/live-sessions/{id}/cohosts/{user_id}` | Removed |
| GET | `/v1/live-sessions/{id}/waiting` | Pending requests, oldest first |
| POST | `/v1/live-sessions/{id}/waiting/{user_id}/admit` | Admitted |
| POST | `/v1/live-sessions/{id}/waiting/{user_id}/deny` | Denied |

## Breakout rooms, polls & whiteboard (`live_breakouts.rs`, `live_polls.rs`, `live_whiteboard.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/live-sessions/{id}/breakout-rooms` | Every current assignment |
| PUT | `/v1/live-sessions/{id}/breakout-rooms` | Replaced |
| DELETE | `/v1/live-sessions/{id}/breakout-rooms` | Everyone back in the main room |
| GET | `/v1/live-sessions/{id}/breakout-rooms/mine` | `null` if not currently assigned to one |
| POST | `/v1/live-sessions/{id}/breakout-rooms/{number}/join` | Ready to connect |
| GET | `/v1/live-sessions/{id}/polls` | Newest first |
| POST | `/v1/live-sessions/{id}/polls` | Opened |
| POST | `/v1/polls/{poll_id}/close` | Closed |
| POST | `/v1/polls/{poll_id}/vote` | Recorded |
| GET | `/v1/live-sessions/{id}/whiteboard` | In drawing order |
| POST | `/v1/live-sessions/{id}/whiteboard` | Added |
| DELETE | `/v1/live-sessions/{id}/whiteboard` | Cleared |

## Integrated IDE (`live_ide.rs`)

The host or a co-host edits and runs code; everyone who can view the session
sees the same code and the latest run's output, read-only. Like the
whiteboard it is polled, not pushed. Code runs in a self-hosted sandboxed
executor (Piston's `/api/v2/execute` API) that only the backend can reach.

| Method | Path | Description |
|---|---|---|
| GET | `/v1/live-sessions/{id}/ide` | The current code, language and latest output |
| PUT | `/v1/live-sessions/{id}/ide` | Saves the code (host or co-host) |
| POST | `/v1/live-sessions/{id}/ide/run` | Runs it in the sandbox and stores the output (host or co-host) |

## Staff & parent-teacher meetings (`meetings.rs`)

| Method | Path | Description |
|---|---|---|
| POST | `/v1/meetings` | Scheduled |
| GET | `/v1/me/meetings` | Ordered by start time |
| GET | `/v1/meetings/{id}` | OK |
| GET | `/v1/meetings/{id}/participants` | Everyone invited, including the creator |
| DELETE | `/v1/meetings/{id}` | Cancelled |
| POST | `/v1/meetings/{id}/participants` | Invited; every current participant |
| DELETE | `/v1/meetings/{id}/participants/{user_id}` | Removed |
| GET | `/v1/meetings/guardian-search` | Matching guardians (at most 20) |
| POST | `/v1/meetings/{id}/join` | Ready to connect |

Meetings are a separate live-class *type* from scheduled sessions (a staff meeting or parent-teacher conference, not tied to a course section) but share the same underlying room-join and media machinery.

## Usage (`usage.rs`)

| Method | Path | Description |
|---|---|---|
| POST | `/v1/live/participation/{id}/leave` | Recorded (or already was, or wasn't this caller's own) |

Explicit leave reporting feeds the platform console's usage display — a participation row with no reported leave is capped at four hours before it stops counting, so a crashed client can't inflate usage indefinitely.
