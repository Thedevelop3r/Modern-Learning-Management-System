//! QR-code check-in (PLAN.md §6): a teacher
//! opens a short-lived check-in window and its QR code carries the raw
//! code in a response header; any actively-enrolled student marks
//! themselves present with it, no `attendance.mark` needed for that one
//! write -- against a real database, see `common::TestEnv`.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use tower::ServiceExt;

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// Sends a raw, bearer-authenticated request and returns the status, the
/// named response header (if present) and the body bytes -- needed for
/// `create_checkin_session`'s own PNG-plus-headers response, which isn't
/// JSON and so can't go through `common::call`.
async fn call_raw(
    lms: &axum::Router,
    host: &str,
    token: &str,
    method: Method,
    uri: &str,
    header_name: &str,
    body: Option<Value>,
) -> (StatusCode, Option<String>, Vec<u8>) {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, host)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("request");
    let response = lms.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let header_value = response
        .headers()
        .get(header_name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, header_value, bytes.to_vec())
}

#[tokio::test]
async fn a_valid_code_checks_in_only_actively_enrolled_students() {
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

    // A second section, so a not-enrolled student's own membership
    // elsewhere doesn't accidentally pass the check.
    let (status, other_section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        &owner,
        Some(json!({"code": "B"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{other_section}");
    let other_section_id = text(&other_section["id"]);

    // Alice is enrolled in A; Zara is enrolled only in B.
    async fn admit_login(
        lms: &axum::Router,
        host: &str,
        owner: &str,
        env: &TestEnv,
        first: &str,
        username: &str,
    ) -> String {
        let (status, admitted) = call(
            lms,
            Method::POST,
            host,
            "/v1/students",
            Some(owner),
            Some(json!({"first_name": first, "last_name": "Test"})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{admitted}");
        let temp = text(&admitted["temporary_password"]);
        let (status, session) = call(
            lms,
            Method::POST,
            host,
            "/v1/auth/login",
            None,
            Some(json!({"login": username, "password": temp})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{session}");
        let temp_token = text(&session["access_token"]);
        let (status, _) = call(
            lms,
            Method::POST,
            host,
            "/v1/auth/change-password",
            Some(&temp_token),
            Some(json!({"current_password": temp, "new_password": PASSWORD})),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        env.login(host, username).await
    }
    let alice_token = admit_login(lms, &host, &owner, &env, "Alice", "alice.test").await;
    let alice_id: String = {
        let (_, list) = send(Method::GET, "/v1/students", &owner, None).await;
        text(
            &list
                .as_array()
                .expect("array")
                .iter()
                .find(|s| s["display_name"] == "Alice Test")
                .expect("alice")["user_id"],
        )
    };
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": alice_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let zara_token = admit_login(lms, &host, &owner, &env, "Zara", "zara.test").await;
    let zara_id: String = {
        let (_, list) = send(Method::GET, "/v1/students", &owner, None).await;
        text(
            &list
                .as_array()
                .expect("array")
                .iter()
                .find(|s| s["display_name"] == "Zara Test")
                .expect("zara")["user_id"],
        )
    };
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{other_section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": zara_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // A student can't open a check-in session.
    let (status, _, _) = call_raw(
        lms,
        &host,
        &alice_token,
        Method::POST,
        &format!("/v1/sections/{section_id}/checkin-sessions"),
        "x-checkin-code",
        Some(json!({"session_date": "2026-10-05"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, code, png) = call_raw(
        lms,
        &host,
        &owner,
        Method::POST,
        &format!("/v1/sections/{section_id}/checkin-sessions"),
        "x-checkin-code",
        Some(json!({"session_date": "2026-10-05"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let code = code.expect("code header present");
    assert!(!png.is_empty(), "a real PNG body was returned");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "PNG signature");

    // Zara isn't enrolled in this section -- refused.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/checkin",
        Some(&zara_token),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // An unknown code 404s.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/checkin",
        Some(&alice_token),
        Some(json!({"code": "not-a-real-code"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Alice, actually enrolled, checks in successfully.
    let (status, result) = call(
        lms,
        Method::POST,
        &host,
        "/v1/checkin",
        Some(&alice_token),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["session_date"], "2026-10-05");

    // The section's own attendance record now shows her present.
    let (_, records) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/attendance?date=2026-10-05"),
        &owner,
        None,
    )
    .await;
    let records = records.as_array().expect("array");
    let alice_record = records
        .iter()
        .find(|r| r["student_user_id"] == alice_id)
        .expect("alice's own attendance record");
    assert_eq!(alice_record["status"], "present");

    // Checking in twice with the same code is a harmless no-op, not an
    // error or a duplicate row.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/checkin",
        Some(&alice_token),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, records_again) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/attendance?date=2026-10-05"),
        &owner,
        None,
    )
    .await;
    assert_eq!(
        records_again.as_array().expect("array").len(),
        1,
        "still one record, not duplicated"
    );
}
