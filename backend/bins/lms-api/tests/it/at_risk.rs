//! Early-warning "at-risk" flags (PLAN.md §6): a
//! student is flagged once at least two of low attendance, missed
//! submissions and a declining grade trend trigger -- against a real
//! database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn students_are_flagged_once_two_signals_trigger() {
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

    // Three students, three scenarios.
    async fn admit(lms: &axum::Router, host: &str, owner: &str, first: &str) -> (String, String) {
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
        (
            text(&admitted["student"]["user_id"]),
            text(&admitted["temporary_password"]),
        )
    }
    async fn enroll(lms: &axum::Router, host: &str, owner: &str, section_id: &str, user_id: &str) {
        let (status, _) = call(
            lms,
            Method::POST,
            host,
            &format!("/v1/sections/{section_id}/enrollments"),
            Some(owner),
            Some(json!({"student_user_id": user_id})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }
    async fn login_username(
        lms: &axum::Router,
        host: &str,
        env: &TestEnv,
        username: &str,
        temp: &str,
    ) -> String {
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

    let (alice_id, alice_temp) = admit(lms, &host, &owner, "Alice").await;
    enroll(lms, &host, &owner, &section_id, &alice_id).await;
    let alice_token = login_username(lms, &host, &env, "alice.test", &alice_temp).await;

    let (basit_id, basit_temp) = admit(lms, &host, &owner, "Basit").await;
    enroll(lms, &host, &owner, &section_id, &basit_id).await;

    let (zara_id, zara_temp) = admit(lms, &host, &owner, "Zara").await;
    enroll(lms, &host, &owner, &section_id, &zara_id).await;

    // Attendance: Alice absent 6 of 8 sessions (25% present, below the
    // 75% threshold); Zara present every session; Basit has no records
    // at all (too few to judge either way).
    for day in 1..=8 {
        let alice_status = if day <= 6 { "absent" } else { "present" };
        let (status, _) = send(
            Method::PUT,
            &format!("/v1/sections/{section_id}/attendance"),
            &owner,
            Some(json!({
                "session_date": format!("2026-09-{day:02}"),
                "records": [
                    {"student_user_id": alice_id, "status": alice_status},
                    {"student_user_id": zara_id, "status": "present"}
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{status}");
    }

    // Missed submissions: two published, already-past-due assignments.
    // Alice and Zara submit both; Basit submits neither.
    let mut missed_assignment_ids = Vec::new();
    for n in 1..=2 {
        let (status, assignment) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/assignments"),
            &owner,
            Some(json!({"title": format!("Past due {n}"), "due_at": "2020-01-01T00:00:00Z"})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{assignment}");
        missed_assignment_ids.push(text(&assignment["id"]));
    }
    for assignment_id in &missed_assignment_ids {
        let (status, submission) = call(
            lms,
            Method::PUT,
            &host,
            &format!("/v1/assignments/{assignment_id}/submissions/me"),
            Some(&alice_token),
            Some(json!({"text_response": "done"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{submission}");
    }

    // Grade trend: four not-yet-due assignments (so they never affect the
    // missed-submissions count), each graded. Basit's scores decline
    // sharply (90, 88 -> 60, 55); Alice's stay flat.
    let mut trend_assignment_ids = Vec::new();
    for n in 1..=4 {
        let (status, assignment) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/assignments"),
            &owner,
            Some(json!({"title": format!("Trend {n}"), "due_at": "2099-01-01T00:00:00Z"})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{assignment}");
        trend_assignment_ids.push(text(&assignment["id"]));
    }
    let alice_scores = [80.0, 81.0, 79.0, 80.0];
    for (assignment_id, score) in trend_assignment_ids.iter().zip(alice_scores) {
        let (status, submission) = call(
            lms,
            Method::PUT,
            &host,
            &format!("/v1/assignments/{assignment_id}/submissions/me"),
            Some(&alice_token),
            Some(json!({"text_response": "work"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{submission}");
        let submission_id = text(&submission["id"]);
        let (status, graded) = send(
            Method::PATCH,
            &format!("/v1/submissions/{submission_id}/grade"),
            &owner,
            Some(json!({"score": score})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{graded}");
    }

    // Basit has no self-service token in this test (never logged in), so
    // his submissions/grades are recorded directly via the owner acting
    // on his behalf isn't possible through the student-only submit
    // endpoint -- instead log him in too.
    let basit_token = login_username(lms, &host, &env, "basit.test", &basit_temp).await;
    let basit_scores = [90.0, 88.0, 60.0, 55.0];
    for (assignment_id, score) in trend_assignment_ids.iter().zip(basit_scores) {
        let (status, submission) = call(
            lms,
            Method::PUT,
            &host,
            &format!("/v1/assignments/{assignment_id}/submissions/me"),
            Some(&basit_token),
            Some(json!({"text_response": "work"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{submission}");
        let submission_id = text(&submission["id"]);
        let (status, graded) = send(
            Method::PATCH,
            &format!("/v1/submissions/{submission_id}/grade"),
            &owner,
            Some(json!({"score": score})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{graded}");
    }

    let zara_token = login_username(lms, &host, &env, "zara.test", &zara_temp).await;
    for assignment_id in &missed_assignment_ids {
        let (status, submission) = call(
            lms,
            Method::PUT,
            &host,
            &format!("/v1/assignments/{assignment_id}/submissions/me"),
            Some(&zara_token),
            Some(json!({"text_response": "done"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{submission}");
    }
    let zara_scores = [80.0, 82.0, 79.0, 81.0];
    for (assignment_id, score) in trend_assignment_ids.iter().zip(zara_scores) {
        let (status, submission) = call(
            lms,
            Method::PUT,
            &host,
            &format!("/v1/assignments/{assignment_id}/submissions/me"),
            Some(&zara_token),
            Some(json!({"text_response": "work"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{submission}");
        let submission_id = text(&submission["id"]);
        let (status, graded) = send(
            Method::PATCH,
            &format!("/v1/submissions/{submission_id}/grade"),
            &owner,
            Some(json!({"score": score})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{graded}");
    }

    // A student without report/grade/attendance permission is refused.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/sections/{section_id}/at-risk-students"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, results) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/at-risk-students"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{results}");
    let results = results.as_array().expect("array");
    assert_eq!(results.len(), 3, "{results:?}");

    let find = |name: &str| {
        results
            .iter()
            .find(|r| {
                r["display_name"]
                    .as_str()
                    .unwrap_or_default()
                    .contains(name)
            })
            .unwrap_or_else(|| panic!("{name} in {results:?}"))
            .clone()
    };

    let alice = find("Alice");
    assert_eq!(alice["attendance_flag"], true);
    assert_eq!(alice["submissions_flag"], false);
    assert_eq!(alice["grade_flag"], false);
    assert_eq!(alice["flags_triggered"], 1);
    assert_eq!(alice["at_risk"], false, "{alice}");

    let basit = find("Basit");
    assert_eq!(basit["attendance_rate"], Value::Null);
    assert_eq!(basit["attendance_flag"], false);
    assert_eq!(basit["missed_submissions"], 2);
    assert_eq!(basit["submissions_flag"], true);
    assert_eq!(basit["grade_flag"], true, "{basit}");
    assert_eq!(basit["flags_triggered"], 2);
    assert_eq!(basit["at_risk"], true, "{basit}");

    let zara = find("Zara");
    assert_eq!(zara["attendance_flag"], false);
    assert_eq!(zara["submissions_flag"], false);
    assert_eq!(zara["grade_flag"], false);
    assert_eq!(zara["flags_triggered"], 0);
    assert_eq!(zara["at_risk"], false);

    // Sorted with the most flagged student first.
    assert_eq!(results[0]["display_name"], basit["display_name"]);

    // A bogus section 404s.
    let (status, _) = send(
        Method::GET,
        "/v1/sections/00000000-0000-0000-0000-000000000000/at-risk-students",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
