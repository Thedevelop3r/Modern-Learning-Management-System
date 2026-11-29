---
sidebar_position: 6
title: Attendance & leave
---

# Attendance & leave

## Attendance (`attendance.rs`, `staff_attendance.rs`, `checkin.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/sections/{id}/attendance` | Attendance records (empty where nothing was marked) |
| PUT | `/v1/sections/{id}/attendance` | Marked |
| GET | `/v1/students/{id}/attendance` | Attendance records |
| GET | `/v1/me/attendance` | Attendance records |
| GET | `/v1/guardian/students/{id}/attendance` | Attendance records |
| GET | `/v1/staff-attendance` | Attendance records |
| PUT | `/v1/staff-attendance` | Marked |
| GET | `/v1/me/staff-attendance` | The caller's own attendance records, most recent first |
| POST | `/v1/sections/{id}/checkin-sessions` | A QR code (PNG) students can check in with |
| POST | `/v1/checkin` | Marked present |

A check-in session's QR code encodes a short-lived token a student's device posts to `POST /v1/checkin` — there's no separate roster-tap flow, the same endpoint handles a student scanning the teacher's displayed code.

## Leave requests (`leave_requests.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/me/leave-requests` | The signed-in user's own leave requests, newest first |
| POST | `/v1/me/leave-requests` | Created |
| GET | `/v1/leave-requests` | Leave requests the caller holds `leave.manage` over, newest first |
| POST | `/v1/leave-requests/{id}/approve` | Approved |
| POST | `/v1/leave-requests/{id}/reject` | Rejected |
