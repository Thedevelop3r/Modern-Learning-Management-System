//! A signed-in user's own calendar (PLAN.md §6's "Calendar (classes,
//! exams, deadlines, events) with iCal export"): their weekly
//! timetable projected onto real dates, plus assignment and quiz due
//! dates and scheduled exams, across every section they're
//! actively enrolled in.
//!
//! Two ways to read it: `GET /v1/me/calendar` (JSON, bearer-authenticated,
//! for this app's own UI) and a public, token-secret `.ics` feed a real
//! calendar app can subscribe to and periodically refetch on its own —
//! it can't send a bearer token, so the URL itself carries the secret,
//! the same shape `report_cards.rs`'s own `GET /v1/verify/{token}`
//! already established for a QR code's public verification link.
//!
//! All date/range arithmetic happens in Postgres, not here (`generate_series`
//! projects the weekly timetable, plain date subtraction bounds the
//! range) — this crate has learned that lesson once already, in
//! `class_reminders.rs`'s own midnight-wraparound bug.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::credentials;
use crate::students::is_calendar_date;
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(my_calendar))
        .routes(routes!(create_feed_token))
        .routes(routes!(calendar_feed))
}

/// The widest range a single request may cover, and the default window a
/// subscribed calendar app's own refetch (no `from`/`to`) gets: 30 days
/// back, 180 forward.
const MAX_RANGE_DAYS: i32 = 210;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CalendarEvent {
    /// Unique within one response; a recurring class period's id also
    /// carries the occurrence's own date, since the same period appears
    /// once per matching day in the range.
    pub id: String,
    /// `class`, `assignment`, `quiz` or `exam`.
    pub kind: String,
    pub title: String,
    /// `YYYY-MM-DDTHH:MM:00`, the organisation's own local wall-clock time
    /// (this schema has never modelled a per-user timezone — see
    /// `timetable_periods`' own convention).
    pub starts_at: String,
    pub ends_at: Option<String>,
    pub location: Option<String>,
    pub course_code: String,
    pub section_code: String,
}

/// Validates and fills in `from`/`to`, defaulting to a 30-day-back/
/// 180-day-forward window from today when both are omitted.
async fn resolve_range(
    conn: &mut PgConnection,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<(String, String), ApiError> {
    let (from, to) = match (from, to) {
        (Some(from), Some(to)) => (from.to_owned(), to.to_owned()),
        _ => {
            let row: (String, String) = sqlx::query_as(
                "SELECT (now()::date - interval '30 days')::date::text, \
                 (now()::date + interval '180 days')::date::text",
            )
            .fetch_one(&mut *conn)
            .await?;
            row
        }
    };
    if !is_calendar_date(&from) || !is_calendar_date(&to) {
        return Err(ApiError::Unprocessable("from/to use YYYY-MM-DD".into()));
    }
    let days: i32 = sqlx::query_scalar("SELECT ($2::date - $1::date)::int")
        .bind(&from)
        .bind(&to)
        .fetch_one(&mut *conn)
        .await?;
    if !(0..=MAX_RANGE_DAYS).contains(&days) {
        return Err(ApiError::Unprocessable(format!(
            "to must be on or after from, and at most {MAX_RANGE_DAYS} days after it"
        )));
    }
    Ok((from, to))
}

/// Every calendar event for `user_id` in `[from, to]`, earliest
/// first by start time. Covers both student enrollments and staff
/// section assignments, plus scheduled live sessions and meetings.
async fn calendar_events(
    conn: &mut PgConnection,
    user_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Vec<CalendarEvent>, ApiError> {
    let mut events = Vec::new();

    #[derive(sqlx::FromRow)]
    struct ClassRow {
        period_id: Uuid,
        occurs_on: String,
        starts_at: String,
        ends_at: String,
        location: Option<String>,
        section_code: String,
        course_code: String,
        course_title: String,
    }
    let classes: Vec<ClassRow> = sqlx::query_as(
        "SELECT tp.id AS period_id, gs::date::text AS occurs_on, \
         to_char(tp.starts_at, 'HH24:MI') AS starts_at, \
         to_char(tp.ends_at, 'HH24:MI') AS ends_at, tp.location, \
         s.code AS section_code, c.code AS course_code, c.title AS course_title \
         FROM generate_series($2::date, $3::date, interval '1 day') AS gs \
         JOIN timetable_periods tp ON tp.day_of_week = extract(dow FROM gs)::smallint \
         JOIN sections s ON s.id = tp.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE ( \
             EXISTS ( \
                 SELECT 1 FROM enrollments e \
                 WHERE e.section_id = s.id AND e.student_user_id = $1 AND e.status = 'active' \
             ) OR EXISTS ( \
                 SELECT 1 FROM role_assignments ra \
                 WHERE ra.scope_type = 'section' AND ra.scope_id = s.id AND ra.user_id = $1 \
             ) \
         ) \
         ORDER BY gs, tp.starts_at",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for class in classes {
        events.push(CalendarEvent {
            id: format!("class:{}:{}", class.period_id, class.occurs_on),
            kind: "class".to_owned(),
            title: format!("{} · {}", class.course_title, class.section_code),
            starts_at: format!("{}T{}:00", class.occurs_on, class.starts_at),
            ends_at: Some(format!("{}T{}:00", class.occurs_on, class.ends_at)),
            location: class.location,
            course_code: class.course_code,
            section_code: class.section_code,
        });
    }

    #[derive(sqlx::FromRow)]
    struct DueRow {
        id: Uuid,
        title: String,
        due_at: String,
        section_code: String,
        course_code: String,
    }
    let assignments: Vec<DueRow> = sqlx::query_as(
        "SELECT a.id, a.title, to_char(a.due_at, 'YYYY-MM-DD\"T\"HH24:MI:SS') AS due_at, \
         s.code AS section_code, c.code AS course_code \
         FROM assignments a \
         JOIN sections s ON s.id = a.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN enrollments e ON e.section_id = s.id \
         WHERE e.student_user_id = $1 AND e.status = 'active' AND a.published \
           AND a.due_at IS NOT NULL \
           AND a.due_at >= $2::date AND a.due_at < ($3::date + interval '1 day') \
         ORDER BY a.due_at",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for assignment in assignments {
        events.push(CalendarEvent {
            id: format!("assignment:{}", assignment.id),
            kind: "assignment".to_owned(),
            title: assignment.title,
            starts_at: assignment.due_at,
            ends_at: None,
            location: None,
            course_code: assignment.course_code,
            section_code: assignment.section_code,
        });
    }

    let quizzes: Vec<DueRow> = sqlx::query_as(
        "SELECT q.id, q.title, to_char(q.due_at, 'YYYY-MM-DD\"T\"HH24:MI:SS') AS due_at, \
         s.code AS section_code, c.code AS course_code \
         FROM quizzes q \
         JOIN sections s ON s.id = q.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN enrollments e ON e.section_id = s.id \
         WHERE e.student_user_id = $1 AND e.status = 'active' AND q.published \
           AND q.due_at IS NOT NULL \
           AND q.due_at >= $2::date AND q.due_at < ($3::date + interval '1 day') \
         ORDER BY q.due_at",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for quiz in quizzes {
        events.push(CalendarEvent {
            id: format!("quiz:{}", quiz.id),
            kind: "quiz".to_owned(),
            title: quiz.title,
            starts_at: quiz.due_at,
            ends_at: None,
            location: None,
            course_code: quiz.course_code,
            section_code: quiz.section_code,
        });
    }

    #[derive(sqlx::FromRow)]
    struct ExamRow {
        id: Uuid,
        title: String,
        exam_date: String,
        starts_at: String,
        ends_at: String,
        room: Option<String>,
        section_code: String,
        course_code: String,
    }
    let exams: Vec<ExamRow> = sqlx::query_as(
        "SELECT ex.id, ex.title, to_char(ex.exam_date, 'YYYY-MM-DD') AS exam_date, \
         to_char(ex.starts_at, 'HH24:MI') AS starts_at, to_char(ex.ends_at, 'HH24:MI') AS ends_at, \
         ex.room, s.code AS section_code, c.code AS course_code \
         FROM exams ex \
         JOIN sections s ON s.id = ex.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE ( \
             EXISTS ( \
                 SELECT 1 FROM enrollments e \
                 WHERE e.section_id = s.id AND e.student_user_id = $1 AND e.status = 'active' \
             ) OR EXISTS ( \
                 SELECT 1 FROM role_assignments ra \
                 WHERE ra.scope_type = 'section' AND ra.scope_id = s.id AND ra.user_id = $1 \
             ) OR ex.created_by = $1 \
         ) \
           AND ex.exam_date >= $2::date AND ex.exam_date <= $3::date \
         ORDER BY ex.exam_date, ex.starts_at",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for exam in exams {
        events.push(CalendarEvent {
            id: format!("exam:{}", exam.id),
            kind: "exam".to_owned(),
            title: exam.title,
            starts_at: format!("{}T{}:00", exam.exam_date, exam.starts_at),
            ends_at: Some(format!("{}T{}:00", exam.exam_date, exam.ends_at)),
            location: exam.room,
            course_code: exam.course_code,
            section_code: exam.section_code,
        });
    }

    #[derive(sqlx::FromRow)]
    struct LiveSessionRow {
        id: Uuid,
        title: String,
        starts_at: String,
        ends_at: String,
        section_code: String,
        course_code: String,
    }
    let live_sessions: Vec<LiveSessionRow> = sqlx::query_as(
        "SELECT ls.id, ls.title, \
         to_char(ls.starts_at, 'YYYY-MM-DD\"T\"HH24:MI:SS') AS starts_at, \
         to_char(ls.ends_at, 'YYYY-MM-DD\"T\"HH24:MI:SS') AS ends_at, \
         s.code AS section_code, c.code AS course_code \
         FROM live_sessions ls \
         JOIN sections s ON s.id = ls.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE ( \
             EXISTS ( \
                 SELECT 1 FROM enrollments e \
                 WHERE e.section_id = s.id AND e.student_user_id = $1 AND e.status = 'active' \
             ) OR EXISTS ( \
                 SELECT 1 FROM role_assignments ra \
                 WHERE ra.scope_type = 'section' AND ra.scope_id = s.id AND ra.user_id = $1 \
             ) OR ls.created_by = $1 \
         ) \
           AND ls.starts_at >= $2::date AND ls.starts_at < ($3::date + interval '1 day') \
         ORDER BY ls.starts_at",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for session in live_sessions {
        events.push(CalendarEvent {
            id: format!("live_session:{}", session.id),
            kind: "live_session".to_owned(),
            title: session.title,
            starts_at: session.starts_at,
            ends_at: Some(session.ends_at),
            location: Some("Live class".to_owned()),
            course_code: session.course_code,
            section_code: session.section_code,
        });
    }

    #[derive(sqlx::FromRow)]
    struct MeetingRow {
        id: Uuid,
        kind: String,
        title: String,
        starts_at: String,
        ends_at: String,
    }
    let meetings: Vec<MeetingRow> = sqlx::query_as(
        "SELECT m.id, m.kind, m.title, \
         to_char(m.starts_at, 'YYYY-MM-DD\"T\"HH24:MI:SS') AS starts_at, \
         to_char(m.ends_at, 'YYYY-MM-DD\"T\"HH24:MI:SS') AS ends_at \
         FROM meetings m \
         JOIN meeting_participants mp ON mp.meeting_id = m.id \
         WHERE mp.user_id = $1 \
           AND m.starts_at >= $2::date AND m.starts_at < ($3::date + interval '1 day') \
         ORDER BY m.starts_at",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for meeting in meetings {
        let label = if meeting.kind == "parent_teacher" {
            "Parent-teacher"
        } else {
            "Staff meeting"
        };
        events.push(CalendarEvent {
            id: format!("meeting:{}", meeting.id),
            kind: "meeting".to_owned(),
            title: meeting.title,
            starts_at: meeting.starts_at,
            ends_at: Some(meeting.ends_at),
            location: Some(label.to_owned()),
            course_code: label.to_owned(),
            section_code: String::new(),
        });
    }

    #[derive(sqlx::FromRow)]
    struct ChildExamRow {
        id: Uuid,
        student_user_id: Uuid,
        student_name: String,
        title: String,
        exam_date: String,
        starts_at: String,
        ends_at: String,
        room: Option<String>,
        section_code: String,
        course_code: String,
    }
    let child_exams: Vec<ChildExamRow> = sqlx::query_as(
        "SELECT ex.id, sg.student_user_id, \
         trim(st.first_name || ' ' || st.last_name) AS student_name, \
         ex.title, to_char(ex.exam_date, 'YYYY-MM-DD') AS exam_date, \
         to_char(ex.starts_at, 'HH24:MI') AS starts_at, to_char(ex.ends_at, 'HH24:MI') AS ends_at, \
         ex.room, s.code AS section_code, c.code AS course_code \
         FROM student_guardians sg \
         JOIN students st ON st.user_id = sg.student_user_id \
         JOIN enrollments e ON e.student_user_id = sg.student_user_id AND e.status = 'active' \
         JOIN exams ex ON ex.section_id = e.section_id \
         JOIN sections s ON s.id = ex.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE sg.guardian_user_id = $1 \
           AND ex.exam_date >= $2::date AND ex.exam_date <= $3::date \
         ORDER BY ex.exam_date, ex.starts_at",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for exam in child_exams {
        events.push(CalendarEvent {
            id: format!("child-exam:{}:{}", exam.student_user_id, exam.id),
            kind: "exam".to_owned(),
            title: format!("{}: {}", exam.student_name, exam.title),
            starts_at: format!("{}T{}:00", exam.exam_date, exam.starts_at),
            ends_at: Some(format!("{}T{}:00", exam.exam_date, exam.ends_at)),
            location: exam.room,
            course_code: exam.course_code,
            section_code: exam.section_code,
        });
    }

    #[derive(sqlx::FromRow)]
    struct HolidayRow {
        id: Uuid,
        name: String,
        starts_on: String,
        ends_on: String,
    }
    let holidays: Vec<HolidayRow> = sqlx::query_as(
        "SELECT id, name, \
         to_char(starts_on, 'YYYY-MM-DD') AS starts_on, \
         to_char(ends_on, 'YYYY-MM-DD') AS ends_on \
         FROM holidays \
         WHERE starts_on <= $2::date AND ends_on >= $1::date \
         ORDER BY starts_on",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await?;
    for holiday in holidays {
        events.push(CalendarEvent {
            id: format!("holiday:{}", holiday.id),
            kind: "holiday".to_owned(),
            title: holiday.name,
            starts_at: format!("{}T00:00:00", holiday.starts_on),
            ends_at: Some(format!("{}T23:59:00", holiday.ends_on)),
            location: Some("School event".to_owned()),
            course_code: "Holiday".to_owned(),
            section_code: String::new(),
        });
    }

    events.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
    Ok(events)
}

#[derive(Debug, Deserialize, IntoParams)]
struct CalendarRangeQuery {
    /// `YYYY-MM-DD`. Both omitted defaults to 30 days back, 180 forward.
    from: Option<String>,
    to: Option<String>,
}

/// The signed-in user's own calendar events in the given range (both
/// `from` and `to` omitted defaults to 30 days back, 180 forward).
#[utoipa::path(
    get,
    path = "/v1/me/calendar",
    tag = "dashboard",
    security(("bearer" = [])),
    params(CalendarRangeQuery),
    responses(
        (status = 200, description = "Calendar events, earliest first", body = [CalendarEvent]),
        (status = 422, description = "Invalid or too-wide date range", body = ProblemDetails)
    )
)]
async fn my_calendar(
    access: Access,
    Query(query): Query<CalendarRangeQuery>,
) -> Result<Json<Vec<CalendarEvent>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let (from, to) = resolve_range(&mut conn, query.from.as_deref(), query.to.as_deref()).await?;
    let events = calendar_events(&mut conn, access.user_id(), &from, &to).await?;
    Ok(Json(events))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CalendarFeedUrl {
    /// A secret URL: anyone who has it can read this user's own calendar,
    /// no sign-in required — paste it into a calendar app's "subscribe by
    /// URL" field. Regenerating replaces it, revoking the old one.
    pub url: String,
}

/// Generates (or regenerates, revoking the old one) the signed-in user's
/// own calendar feed URL.
#[utoipa::path(
    post,
    path = "/v1/me/calendar-feed-token",
    tag = "dashboard",
    security(("bearer" = [])),
    responses((status = 200, description = "The feed URL, with a fresh secret token", body = CalendarFeedUrl))
)]
async fn create_feed_token(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<CalendarFeedUrl>, ApiError> {
    let bytes: [u8; 32] = rand::random();
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let hash = Sha256::digest(token.as_bytes()).to_vec();
    sqlx::query(
        "INSERT INTO calendar_feed_tokens (user_id, token_hash) VALUES ($1, $2) \
         ON CONFLICT (user_id) DO UPDATE SET token_hash = $2, created_at = now()",
    )
    .bind(access.user_id())
    .bind(&hash)
    .execute(access.db())
    .await?;
    let url = format!(
        "{}/v1/calendar-feed/{token}",
        credentials::sign_in_url(&state, &access.user.tenant).await
    );
    Ok(Json(CalendarFeedUrl { url }))
}

fn escape_ics_text(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace(';', "\\;")
        .replace('\n', "\\n")
}

/// `dtstamp` is `now()` in RFC 5545's own `YYYYMMDDTHHMMSSZ` UTC form —
/// fetched from Postgres by the caller rather than computed here, so this
/// module still never does its own date arithmetic.
fn render_ics(events: &[CalendarEvent], dtstamp: &str) -> String {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    out.push_str("PRODID:-//Modern LMS//Calendar//EN\r\n");
    out.push_str("CALSCALE:GREGORIAN\r\n");
    for event in events {
        out.push_str("BEGIN:VEVENT\r\n");
        out.push_str(&format!("UID:{}@modernlms\r\n", event.id));
        out.push_str(&format!("DTSTAMP:{dtstamp}\r\n"));
        out.push_str(&format!(
            "DTSTART:{}\r\n",
            event.starts_at.replace(['-', ':'], "")
        ));
        if let Some(ends_at) = &event.ends_at {
            out.push_str(&format!("DTEND:{}\r\n", ends_at.replace(['-', ':'], "")));
        }
        out.push_str(&format!("SUMMARY:{}\r\n", escape_ics_text(&event.title)));
        if let Some(location) = &event.location {
            out.push_str(&format!("LOCATION:{}\r\n", escape_ics_text(location)));
        }
        let description = if event.section_code.is_empty() {
            event.course_code.clone()
        } else {
            format!("{} · {}", event.course_code, event.section_code)
        };
        if !description.is_empty() {
            out.push_str(&format!("DESCRIPTION:{}\r\n", escape_ics_text(&description)));
        }
        out.push_str("END:VEVENT\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

/// Public and tenant-scoped, like `report_cards.rs`'s own `/v1/verify/
/// {token}`: whoever has the URL reads it, no sign-in required.
#[utoipa::path(
    get,
    path = "/v1/calendar-feed/{token}",
    tag = "dashboard",
    params(
        ("token" = String, Path, description = "The feed's own secret token"),
        CalendarRangeQuery
    ),
    responses(
        (status = 200, description = "An iCalendar (.ics) feed", body = String, content_type = "text/calendar"),
        (status = 404, description = "No such feed token", body = ProblemDetails)
    )
)]
async fn calendar_feed(
    tenant: Tenant,
    Path(token): Path<String>,
    Query(query): Query<CalendarRangeQuery>,
) -> Result<Response, ApiError> {
    let hash = Sha256::digest(token.as_bytes()).to_vec();
    let mut conn = tenant.db.acquire().await?;
    let user_id: Uuid =
        sqlx::query_scalar("SELECT user_id FROM calendar_feed_tokens WHERE token_hash = $1")
            .bind(&hash)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| ApiError::NotFound("No such feed token".into()))?;

    let (from, to) = resolve_range(&mut conn, query.from.as_deref(), query.to.as_deref()).await?;
    let events = calendar_events(&mut conn, user_id, &from, &to).await?;
    let dtstamp: String = sqlx::query_scalar(
        "SELECT to_char(now() AT TIME ZONE 'UTC', 'YYYYMMDD\"T\"HH24MISS\"Z\"')",
    )
    .fetch_one(&mut *conn)
    .await?;
    let body = render_ics(&events, &dtstamp);

    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                "text/calendar; charset=utf-8".to_owned(),
            ),
            (
                header::CONTENT_DISPOSITION,
                "inline; filename=\"calendar.ics\"".to_owned(),
            ),
        ],
        body,
    )
        .into_response())
}
