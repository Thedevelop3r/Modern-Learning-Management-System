//! The self-service calendar (PLAN.md §6's "Calendar ... with iCal
//! export"): a student's weekly timetable projected onto real
//! dates, plus assignment/quiz due dates and scheduled exams, read either as JSON
//! (bearer-authenticated) or as a public, secret-token `.ics` feed a real
//! calendar app could subscribe to -- against a real database, see
//! `common::TestEnv`.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use tower::ServiceExt;

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// Fetches a raw URL directly (unauthenticated, the way a real calendar
/// app would) and returns the status, content-type header and body text.
async fn fetch_raw(
    lms: &axum::Router,
    host: &str,
    path: &str,
) -> (StatusCode, Option<String>, String) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(header::HOST, host)
        .body(Body::empty())
        .expect("request");
    let response = lms.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        content_type,
        String::from_utf8(bytes.to_vec()).expect("utf8"),
    )
}

#[tokio::test]
async fn a_students_calendar_combines_classes_and_due_dates_and_subscribes_by_url() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science"})),
    )
    .await;
    let department_id = text(&cs["id"]);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "department_id": department_id})),
    )
    .await;
    let course_id = text(&course["id"]);
    let (_, year) = send(
        Method::POST,
        "/v1/academic-years",
        &owner,
        Some(json!({
            "name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    let year_id = text(&year["id"]);
    let (_, term) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        &owner,
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term_id = text(&term["id"]);
    let (_, offering) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": course_id, "term_id": term_id})),
    )
    .await;
    let offering_id = text(&offering["id"]);
    let (status, section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        &owner,
        Some(json!({"code": "A"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    let section_id = text(&section["id"]);

    // A weekly class period -- day_of_week 3 (Wednesday), but the exact
    // weekday doesn't matter: the calendar range below spans a full 7
    // days, so it's guaranteed to contain exactly one occurrence.
    let (status, period) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/timetable"),
        &owner,
        Some(json!({"day_of_week": 3, "starts_at": "09:00", "ends_at": "09:45", "location": "Room 12"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{period}");

    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "Essay 1", "due_at": "2026-10-03T10:00:00Z"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");

    let (status, quiz) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/quizzes"),
        &owner,
        Some(json!({"title": "Quiz 1", "due_at": "2026-10-04T12:00:00Z"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quiz}");

    let (status, exam) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/exams"),
        &owner,
        Some(json!({
            "title": "Midterm", "exam_date": "2026-10-05",
            "starts_at": "09:00", "ends_at": "11:00", "room": "Hall B"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{exam}");

    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Zara", "last_name": "Khan"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_temp = text(&zara["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "zara.khan", "password": zara_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": zara_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let zara_token = env.login(&host, "zara.khan").await;

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": text(&zara["student"]["user_id"])})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Validation: a malformed date, and a range wider than the cap.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/calendar?from=not-a-date&to=2026-10-07",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/calendar?from=2026-01-01&to=2026-12-31",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "range too wide");

    // A real week-long range: one class occurrence, the assignment, the
    // quiz and the exam, all combined and sorted by start time.
    let (status, calendar) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/calendar?from=2026-10-01&to=2026-10-07",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{calendar}");
    let events = calendar.as_array().expect("array");
    assert_eq!(events.len(), 4, "{events:?}");

    let class_event = events
        .iter()
        .find(|e| e["kind"] == "class")
        .expect("class event present");
    assert_eq!(class_event["title"], "Programming Fundamentals · A");
    assert_eq!(class_event["location"], "Room 12");
    assert!(
        class_event["starts_at"]
            .as_str()
            .expect("string")
            .ends_with("T09:00:00"),
        "{class_event}"
    );

    let assignment_event = events
        .iter()
        .find(|e| e["kind"] == "assignment")
        .expect("assignment event present");
    assert_eq!(assignment_event["title"], "Essay 1");

    let quiz_event = events
        .iter()
        .find(|e| e["kind"] == "quiz")
        .expect("quiz event present");
    assert_eq!(quiz_event["title"], "Quiz 1");

    let exam_event = events
        .iter()
        .find(|e| e["kind"] == "exam")
        .expect("exam event present");
    assert_eq!(exam_event["title"], "Midterm");
    assert_eq!(exam_event["location"], "Hall B");
    assert!(
        exam_event["starts_at"]
            .as_str()
            .expect("string")
            .ends_with("T09:00:00"),
        "{exam_event}"
    );

    // All four kinds are merged into a single list sorted by start time
    // (whichever day the timetable period actually lands on this week).
    let starts: Vec<&str> = events
        .iter()
        .map(|e| e["starts_at"].as_str().expect("string"))
        .collect();
    let mut sorted = starts.clone();
    sorted.sort();
    assert_eq!(starts, sorted, "{events:?}");

    // The subscribe URL: a secret token, no bearer auth needed to read it.
    let (status, feed) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/calendar-feed-token",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{feed}");
    let feed_url = text(&feed["url"]);
    let feed_path = feed_url
        .split_once("/v1/calendar-feed/")
        .map(|(_, rest)| format!("/v1/calendar-feed/{rest}"))
        .expect("feed url shape");

    // An explicit range: the default window is relative to today (30 days
    // back), so these fixed October dates would otherwise age out of it.
    const FEED_RANGE: &str = "?from=2026-10-01&to=2026-10-07";
    let (status, content_type, body) =
        fetch_raw(lms, &host, &format!("{feed_path}{FEED_RANGE}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        content_type.as_deref(),
        Some("text/calendar; charset=utf-8")
    );
    assert!(body.starts_with("BEGIN:VCALENDAR"), "{body}");
    assert!(body.contains("SUMMARY:Essay 1"), "{body}");
    assert!(body.contains("SUMMARY:Quiz 1"), "{body}");
    assert!(body.contains("SUMMARY:Midterm"), "{body}");
    assert!(body.contains("LOCATION:Room 12"), "{body}");
    assert!(body.contains("LOCATION:Hall B"), "{body}");
    assert!(body.contains("END:VCALENDAR"));

    // A bogus token 404s outright.
    let (status, _, _) = fetch_raw(lms, &host, "/v1/calendar-feed/not-a-real-token").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Regenerating revokes the old token: the URL that just worked now
    // 404s, and the new one works instead.
    let (status, feed2) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/calendar-feed-token",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let feed2_url = text(&feed2["url"]);
    assert_ne!(feed2_url, feed_url, "regenerating changes the token");

    let (status, _, _) = fetch_raw(lms, &host, &feed_path).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the old token is revoked");

    let feed2_path = feed2_url
        .split_once("/v1/calendar-feed/")
        .map(|(_, rest)| format!("/v1/calendar-feed/{rest}"))
        .expect("feed url shape");
    let (status, _, body2) = fetch_raw(lms, &host, &format!("{feed2_path}{FEED_RANGE}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body2.contains("SUMMARY:Essay 1"));
}
