//! The guardian portal (PLAN.md §6): a guardian sees
//! attendance, grades, announcements and fee status for *their own* linked
//! students, and nothing for anyone else's — plus "guardian
//! notifications on absence" — against a real database, see
//! `common::TestEnv`.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{TestEnv, call};
use serde_json::{Value, json};
use tower::ServiceExt;

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// Downloads a PDF endpoint directly (`common::call` only parses JSON
/// bodies), returning the status and whether the body looks like a real PDF.
async fn get_pdf(lms: &axum::Router, host: &str, uri: &str, token: &str) -> (StatusCode, bool) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, host)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .expect("request");
    let response = lms.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, bytes.starts_with(b"%PDF"))
}

#[tokio::test]
async fn guardians_see_only_their_own_linked_students() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // Structure: a department, one 3-credit course, a grade scale, and one
    // term with a single graded, published section.
    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science"})),
    )
    .await;
    let department_id = text(&cs["id"]);
    let (status, _) = send(
        Method::POST,
        "/v1/grade-scales",
        &owner,
        Some(json!({
            "name": "Percentage", "is_default": true,
            "bands": [
                {"min_percent": 0, "max_percent": 59.99, "label": "F", "is_passing": false, "grade_points": 0.0},
                {"min_percent": 60, "max_percent": 100, "label": "P", "grade_points": 4.0}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({
            "code": "CS101", "title": "Programming Fundamentals",
            "department_id": department_id, "credit_hours": 3.0
        })),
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

    // Two students, each with their own guardian -- Zara's mother Sana must
    // never see anything of Omar's, and vice versa.
    let (status, zara_admitted) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({
            "first_name": "Zara", "last_name": "Khan", "date_of_birth": "2016-05-20",
            "guardians": [{"first_name": "Sana", "last_name": "Khan", "email": "sana@example.com", "relationship": "mother", "consent_recorded": true}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara_admitted}");
    let zara_id = text(&zara_admitted["student"]["user_id"]);
    let zara_temp = text(&zara_admitted["temporary_password"]);
    let sana_id = text(&zara_admitted["new_guardians"][0]["user_id"]);
    let sana_temp = text(&zara_admitted["new_guardians"][0]["temporary_password"]);
    let sana_username = text(&zara_admitted["new_guardians"][0]["username"]);

    let (status, omar_admitted) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({
            "first_name": "Omar", "last_name": "Sheikh", "date_of_birth": "2016-08-11",
            "guardians": [{"first_name": "Basit", "last_name": "Sheikh", "email": "basit@example.com", "relationship": "father", "consent_recorded": true}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{omar_admitted}");
    let omar_id = text(&omar_admitted["student"]["user_id"]);
    let omar_temp = text(&omar_admitted["temporary_password"]);

    // Every admitted account starts on a temporary password; sign in with
    // it once and set the shared test password, same as every other e2e
    // test that needs a working student session afterward.
    let set_password = |username: &str, temp: &str| {
        let (host, username, temp) = (host.clone(), username.to_owned(), temp.to_owned());
        async move {
            let (status, session) = call(
                lms,
                Method::POST,
                &host,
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
                &host,
                "/v1/auth/change-password",
                Some(&temp_token),
                Some(json!({"current_password": temp, "new_password": common::PASSWORD})),
            )
            .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
    };
    set_password("zara.khan", &zara_temp).await;
    set_password("omar.sheikh", &omar_temp).await;

    // Both students enrolled, graded (Zara 85%, so a real, non-zero,
    // hand-checkable GPA) and the section published.
    for (student_id, score) in [(&zara_id, 85.0), (&omar_id, 70.0)] {
        let (status, _) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/enrollments"),
            &owner,
            Some(json!({"student_user_id": student_id})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let (status, assignment) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/assignments"),
            &owner,
            Some(json!({"title": "Final", "max_points": 100})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{assignment}");
        // Each student's own assignment (submissions are per-student, so a
        // second one reuses the same assignment id fine).
        let assignment_id = text(&assignment["id"]);
        let student_token = env
            .login(
                &host,
                if student_id == &zara_id {
                    "zara.khan"
                } else {
                    "omar.sheikh"
                },
            )
            .await;
        let (status, _) = call(
            lms,
            Method::PUT,
            &host,
            &format!("/v1/assignments/{assignment_id}/submissions/me"),
            Some(&student_token),
            Some(json!({"text_response": "done"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (_, my_sub) = call(
            lms,
            Method::GET,
            &host,
            &format!("/v1/assignments/{assignment_id}/submissions/me"),
            Some(&student_token),
            None,
        )
        .await;
        let submission_id = text(&my_sub["id"]);
        let (status, graded) = send(
            Method::PATCH,
            &format!("/v1/submissions/{submission_id}/grade"),
            &owner,
            Some(json!({"score": score})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{graded}");
    }
    let (status, published) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/publish-results"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");

    // Zara is marked absent -- her guardian should be emailed and in-app
    // notified; Omar's guardian should hear nothing about it. Any date
    // works here (attendance isn't scheduling-window-sensitive the way
    // class_reminders.rs's live `now()` math is), so a fixed one avoids a
    // `time`/`chrono` dependency this test doesn't otherwise need.
    let session_date = "2026-09-16";
    let (status, _) = send(
        Method::PUT,
        &format!("/v1/sections/{section_id}/attendance"),
        &owner,
        Some(json!({
            "session_date": session_date,
            "records": [
                {"student_user_id": zara_id, "status": "absent"},
                {"student_user_id": omar_id, "status": "present"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{status}");

    // A section-scoped announcement, visible to anyone enrolled there.
    let (status, _) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({
            "scope_type": "section", "scope_id": section_id,
            "title": "Midterm moved", "body": "The midterm moves to next Monday."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // An ad-hoc invoice for Zara only.
    let (status, _) = send(
        Method::POST,
        "/v1/invoices",
        &owner,
        Some(json!({
            "student_user_id": zara_id, "term_id": term_id,
            "description": "Field trip", "amount": 500.0, "due_on": "2026-10-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Sana (Zara's mother) signs in and sets a real password.
    let (status, session) = send(
        Method::POST,
        "/v1/auth/login",
        "",
        Some(json!({"login": sana_username, "password": sana_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let sana_temp_token = text(&session["access_token"]);
    let (status, _) = send(
        Method::POST,
        "/v1/auth/change-password",
        &sana_temp_token,
        Some(json!({"current_password": sana_temp, "new_password": common::PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let sana_token = env.login(&host, &sana_username).await;

    // 1. Attendance: sees Zara's absence, in her own words.
    let (status, attendance) = send(
        Method::GET,
        &format!("/v1/guardian/students/{zara_id}/attendance"),
        &sana_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{attendance}");
    let records = attendance.as_array().expect("array");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["status"], "absent");

    // 2. Grades: a real, hand-checkable GPA (85% -> grade points 4.0 on
    // this scale, so term GPA and CGPA both come out to exactly 4.0).
    let (status, gpa) = send(
        Method::GET,
        &format!("/v1/guardian/students/{zara_id}/gpa"),
        &sana_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{gpa}");
    assert_eq!(gpa["cgpa"], 4.0, "{gpa}");
    assert_eq!(gpa["terms"][0]["gpa"], 4.0, "{gpa}");

    // 2b. Report card and transcript download too (a real PDF each).
    let (status, is_pdf) = get_pdf(
        lms,
        &host,
        &format!("/v1/guardian/students/{zara_id}/report-card/{term_id}"),
        &sana_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(is_pdf);
    let (status, is_pdf) = get_pdf(
        lms,
        &host,
        &format!("/v1/guardian/students/{zara_id}/transcript"),
        &sana_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(is_pdf);

    // 3. Announcements: the section-scoped one, since Zara is enrolled there.
    let (status, announcements) = send(
        Method::GET,
        &format!("/v1/guardian/students/{zara_id}/announcements"),
        &sana_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{announcements}");
    let titles: Vec<&str> = announcements
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|item| item["title"].as_str())
        .collect();
    assert_eq!(titles, ["Midterm moved"]);

    // 4. Fee status: the ad-hoc invoice, pending.
    let (status, invoices) = send(
        Method::GET,
        &format!("/v1/guardian/students/{zara_id}/invoices"),
        &sana_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invoices}");
    let invoices = invoices.as_array().expect("array");
    assert_eq!(invoices.len(), 1);
    assert_eq!(invoices[0]["description"], "Field trip");
    assert_eq!(invoices[0]["status"], "pending");

    // Cross-guardian isolation: every one of the same five endpoints, for
    // Omar (not Sana's own child), is forbidden.
    for uri in [
        format!("/v1/guardian/students/{omar_id}/attendance"),
        format!("/v1/guardian/students/{omar_id}/gpa"),
        format!("/v1/guardian/students/{omar_id}/announcements"),
        format!("/v1/guardian/students/{omar_id}/invoices"),
    ] {
        let (status, body) = send(Method::GET, &uri, &sana_token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
    }
    let (status, _) = get_pdf(
        lms,
        &host,
        &format!("/v1/guardian/students/{omar_id}/report-card/{term_id}"),
        &sana_token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = get_pdf(
        lms,
        &host,
        &format!("/v1/guardian/students/{omar_id}/transcript"),
        &sana_token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A student on their own can't reach the guardian endpoints for
    // themselves either -- these are for a genuine guardian relationship,
    // not a looser "some data about this user_id" check.
    let zara_token = env.login(&host, "zara.khan").await;
    let (status, _) = send(
        Method::GET,
        &format!("/v1/guardian/students/{zara_id}/attendance"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Guardian notifications on absence: Sana was emailed and in-app
    // notified about Zara; Basit (Omar's father, present today) got neither.
    assert!(
        env.outbox.last_to("sana@example.com").is_some(),
        "Zara's guardian should have an absence email"
    );
    assert!(
        env.outbox.last_to("basit@example.com").is_none(),
        "Omar's guardian shouldn't hear about someone else's absence"
    );
    let (status, sana_notifications) =
        send(Method::GET, "/v1/me/notifications", &sana_token, None).await;
    assert_eq!(status, StatusCode::OK, "{sana_notifications}");
    let titles: Vec<&str> = sana_notifications
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|item| item["title"].as_str())
        .collect();
    assert!(
        titles.iter().any(|title| title.contains("absent")),
        "{titles:?}"
    );

    // The guardian list endpoint (`/v1/me/students`, pre-existing) still
    // reflects exactly Sana's own child.
    let (status, my_students) = send(Method::GET, "/v1/me/students", &sana_token, None).await;
    assert_eq!(status, StatusCode::OK, "{my_students}");
    let names: Vec<&str> = my_students
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|student| student["first_name"].as_str())
        .collect();
    assert_eq!(names, ["Zara"]);
    let _ = sana_id; // exercised via the login above
}
