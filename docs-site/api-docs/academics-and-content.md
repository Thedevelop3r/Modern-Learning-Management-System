---
sidebar_position: 3
title: Academics & content
---

# Academics & content

## Courses, curriculum & sections (`courses.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/courses` | Courses |
| POST | `/v1/courses` | Created |
| PATCH | `/v1/courses/{id}` | Updated |
| DELETE | `/v1/courses/{id}` | Deleted, with its curriculum entries and course-scoped roles |
| GET | `/v1/programs/{id}/courses` | Curriculum |
| PUT | `/v1/programs/{id}/courses/{course_id}` | Added or updated |
| DELETE | `/v1/programs/{id}/courses/{course_id}` | Removed from the curriculum |
| GET | `/v1/offerings` | Course offerings |
| POST | `/v1/offerings` | Created |
| DELETE | `/v1/offerings/{id}` | Deleted |
| GET | `/v1/offerings/{id}/sections` | Sections |
| POST | `/v1/offerings/{id}/sections` | Created |
| PATCH | `/v1/sections/{id}` | Updated |
| DELETE | `/v1/sections/{id}` | Deleted, with the roles, timetable and content scoped to it |
| GET | `/v1/sections/{id}/teachers` | Section staff |

A course can name another course as a `prerequisite_course_id`; `create_course`/`update_course` reject a prerequisite that would form a cycle, and enrolment (see [Enrolment & admissions](./enrollment-and-admissions)) checks completion of it.

## Programs & promotion (`programs.rs`, `promotion.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/programs` | Programs |
| POST | `/v1/programs` | Created |
| PATCH | `/v1/programs/{id}` | Updated; existing student IDs keep the old code |
| DELETE | `/v1/programs/{id}` | Deleted |
| GET | `/v1/programs/{id}/levels` | Levels, ordered by sequence |
| POST | `/v1/programs/{id}/levels` | Created |
| PATCH | `/v1/programs/{id}/levels/{level_id}` | Updated |
| DELETE | `/v1/programs/{id}/levels/{level_id}` | Deleted |
| GET | `/v1/program-levels/{id}/promotion-rule` | The level's promotion rule |
| PUT | `/v1/program-levels/{id}/promotion-rule` | Saved |
| PUT | `/v1/students/{id}/level` | Placed |
| POST | `/v1/program-levels/{id}/promote` | Every student evaluated and newly decided this run |
| GET | `/v1/me/promotion-history` | The signed-in student's own promotion decisions, newest first |
| GET | `/v1/students/{id}/promotion-history` | A student's promotion decisions, newest first |

## Academic calendar & timetable (`calendar.rs`, `timetable.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/academic-years` | Academic years |
| POST | `/v1/academic-years` | Created |
| PATCH | `/v1/academic-years/{id}` | Updated |
| DELETE | `/v1/academic-years/{id}` | Deleted with its terms |
| POST | `/v1/academic-years/{id}/terms` | Created |
| PATCH | `/v1/terms/{id}` | Updated |
| DELETE | `/v1/terms/{id}` | Deleted |
| GET | `/v1/holidays` | Holidays |
| POST | `/v1/holidays` | Created |
| PATCH | `/v1/holidays/{id}` | Updated |
| DELETE | `/v1/holidays/{id}` | Deleted |
| GET | `/v1/sections/{id}/timetable` | Periods |
| POST | `/v1/sections/{id}/timetable` | Created |
| PATCH | `/v1/timetable/{id}` | Updated |
| DELETE | `/v1/timetable/{id}` | Deleted |
| GET | `/v1/me/timetable` | Periods |

## Lesson content & video (`content.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/sections/{id}/content` | Modules with lessons |
| POST | `/v1/sections/{id}/modules` | Created |
| PATCH | `/v1/modules/{id}` | Updated |
| DELETE | `/v1/modules/{id}` | Deleted, with its lessons and their files |
| POST | `/v1/modules/{id}/lessons` | Created |
| PATCH | `/v1/lessons/{id}` | Updated |
| DELETE | `/v1/lessons/{id}` | Deleted, with its file if any |
| GET | `/v1/lessons/{id}/download` | Download URL |
| GET | `/v1/lessons/{id}/hls` | Transcode status |
| GET | `/v1/lesson-playback/{token}/manifest` | HLS manifest (public — token-authenticated, not a bearer token) |
| GET | `/v1/lesson-playback/{token}/segments/{name}` | HLS segment (public — token-authenticated) |
| POST | `/v1/lessons/{id}/complete` | Marked complete |

A video lesson's manifest/segment URLs are short-lived, per-user capability tokens rather than direct storage links or bearer-token-gated endpoints — this lets a manager preview an unpublished video while every other viewer stays gated behind availability/prerequisite checks that are re-verified on every manifest fetch. See the backend diff history for `content.rs` for the full design rationale if you're extending it.

## Coursework (`coursework.rs`, `rubrics.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/sections/{id}/assignments` | Assignments |
| POST | `/v1/sections/{id}/assignments` | Created |
| PATCH | `/v1/assignments/{id}` | Updated |
| DELETE | `/v1/assignments/{id}` | Deleted, with its submissions and their files |
| GET | `/v1/assignments/{id}/submissions` | Submissions |
| GET | `/v1/assignments/{id}/submissions/me` | The submission, or null |
| PUT | `/v1/assignments/{id}/submissions/me` | Submitted |
| PATCH | `/v1/submissions/{id}/grade` | Graded |
| GET | `/v1/submissions/{id}/download` | Download URL |
| GET | `/v1/me/assignments` | Assignments |
| GET | `/v1/sections/{id}/gradebook` | Gradebook |
| GET | `/v1/submissions/{id}/annotations` | Annotations |
| POST | `/v1/submissions/{id}/annotations` | Created |
| DELETE | `/v1/annotations/{id}` | Removed |
| GET | `/v1/assignments/{id}/rubric` | The rubric, or null |
| PUT | `/v1/assignments/{id}/rubric` | Saved |
| DELETE | `/v1/assignments/{id}/rubric` | Removed |
| GET | `/v1/submissions/{id}/rubric-scores` | Per-criterion scores |
| PUT | `/v1/submissions/{id}/rubric-scores` | Graded |

## Quizzes & question bank (`quizzes.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/sections/{id}/questions` | Questions |
| POST | `/v1/sections/{id}/questions` | Created |
| PATCH | `/v1/questions/{id}` | Updated |
| DELETE | `/v1/questions/{id}` | Deleted |
| GET | `/v1/sections/{id}/quizzes` | Quizzes |
| POST | `/v1/sections/{id}/quizzes` | Created |
| PATCH | `/v1/quizzes/{id}` | Updated |
| DELETE | `/v1/quizzes/{id}` | Deleted, with its items and attempts |
| GET | `/v1/quizzes/{id}/items` | Items |
| PUT | `/v1/quizzes/{id}/items` | Replaced |
| POST | `/v1/quizzes/{id}/attempts` | Started (or resumed) |
| GET | `/v1/attempts/{id}` | The attempt |
| PUT | `/v1/attempts/{id}/submit` | Graded (an essay/file-upload answer is left pending review) |
| GET | `/v1/quizzes/{id}/attempts` | Attempts |
| PATCH | `/v1/attempts/{attempt_id}/answers/{question_id}/grade` | Graded |
| GET | `/v1/attempts/{attempt_id}/answers/{question_id}/download` | Download URL |
| GET | `/v1/me/quizzes` | Quizzes |

## Exams (`exams.rs`)

| Method | Path | Description |
|---|---|---|
| GET | `/v1/sections/{id}/exams` | Exams |
| POST | `/v1/sections/{id}/exams` | Created |
| GET | `/v1/exams/{id}/seating` | Seat assignments (empty where nothing was assigned) |
| PUT | `/v1/exams/{id}/seating` | Assigned |
| GET | `/v1/exams/{id}/accommodations` | Accommodations (empty where none are set) |
| PUT | `/v1/exams/{id}/accommodations/{student_id}` | Set |
| GET | `/v1/exams/{id}/moderation-notes` | Notes (empty where none exist) |
| POST | `/v1/exams/{id}/moderation-notes` | Added |
| GET | `/v1/me/exams` | Upcoming exams |
