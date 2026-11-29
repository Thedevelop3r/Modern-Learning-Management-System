//! Assignments, submissions, grading and the basic gradebook — against real
//! Postgres, MinIO and NATS. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

/// Structure, a term, an offering and one section a test can assign work to.
async fn make_section(lms: &axum::Router, host: &str, owner: &str) -> String {
    let send = |method: Method, uri: &str, body: Option<Value>| {
        let (host, uri, owner) = (host.to_owned(), uri.to_owned(), owner.to_owned());
        async move { call(lms, method, &host, &uri, Some(&owner), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (_, campus) = send(
        Method::POST,
        "/v1/campuses",
        Some(json!({"code": "LHR", "name": "Lahore"})),
    )
    .await;
    let campus_id = text(&campus["id"]);
    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        Some(json!({"code": "CS", "name": "Computer Science", "campus_id": campus_id})),
    )
    .await;
    let cs_id = text(&cs["id"]);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "department_id": cs_id})),
    )
    .await;
    let course_id = text(&course["id"]);
    let (_, year) = send(
        Method::POST,
        "/v1/academic-years",
        Some(json!({
            "name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    let year_id = text(&year["id"]);
    let (_, term) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term_id = text(&term["id"]);
    let (_, offering) = send(
        Method::POST,
        "/v1/offerings",
        Some(json!({"course_id": course_id, "term_id": term_id})),
    )
    .await;
    let offering_id = text(&offering["id"]);
    let (status, section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        Some(json!({"code": "A", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    text(&section["id"])
}

/// Admits an adult student, enrols them in `section_id` and returns
/// `(user_id, token)` with the temporary password already changed.
async fn enrolled_student(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    first: &str,
    section_id: &str,
) -> (String, String) {
    let (status, admitted) = call(
        lms,
        Method::POST,
        host,
        "/v1/students",
        Some(owner),
        Some(json!({
            "first_name": first, "last_name": "Test", "date_of_birth": "2000-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let user_id = admitted["student"]["user_id"]
        .as_str()
        .expect("id")
        .to_owned();
    let username = admitted["student"]["username"]
        .as_str()
        .expect("username")
        .to_owned();
    let temp_password = admitted["temporary_password"]
        .as_str()
        .expect("password")
        .to_owned();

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

    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": temp_password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = session["access_token"].as_str().expect("token").to_owned();
    let (status, changed) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": temp_password, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{changed}");
    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let token = session["access_token"].as_str().expect("token").to_owned();
    (user_id, token)
}

#[tokio::test]
async fn assignments_are_submitted_and_graded() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps3", "owner@gps3.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let section_id = make_section(lms, &host, &owner).await;
    let (frank_id, frank_token) = enrolled_student(lms, &host, &owner, "Frank", &section_id).await;

    // Validation.
    let (status, bad_points) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "Essay 1", "max_points": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_points}");
    let (status, bad_due) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "Essay 1", "due_at": "not-a-date"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_due}");

    // A far-future due date so this assignment is never late.
    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({
            "title": "Essay 1", "instructions": "Write 500 words",
            "due_at": "2099-01-01T00:00:00Z", "max_points": 100
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = text(&assignment["id"]);

    let (status, list) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().expect("array").len(), 1);

    // The student sees it, unsubmitted.
    let (status, mine) = send(Method::GET, "/v1/me/assignments", &frank_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let mine = mine.as_array().expect("array");
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["submitted"], false);
    assert_eq!(mine[0]["score"], Value::Null);

    // Submit text only.
    let submit_uri = format!("/v1/assignments/{assignment_id}/submissions/me");
    let (status, submission) = send(
        Method::PUT,
        &submit_uri,
        &frank_token,
        Some(json!({"text_response": "Here is my essay."})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{submission}");
    assert_eq!(submission["late"], false);
    assert_eq!(submission["upload_url"], Value::Null);
    let submission_id = text(&submission["id"]);

    let (status, mine) = send(Method::GET, "/v1/me/assignments", &frank_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        mine.as_array().expect("array")[0]["submitted"],
        true,
        "{mine:?}"
    );

    // Grade it.
    let (status, bad_score) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        &owner,
        Some(json!({"score": 150})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_score}");
    let (status, negative) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        &owner,
        Some(json!({"score": -1})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{negative}");
    let (status, graded) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        &owner,
        Some(json!({"score": 85, "feedback": "Good start"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graded}");
    assert_eq!(graded["score"], 85.0);

    let (status, mine) = send(Method::GET, "/v1/me/assignments", &frank_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine.as_array().expect("array")[0]["score"], 85.0);

    // A no-permission role can't grade or create assignments.
    let librarian = env
        .user_with_role(&host, "lib@gps3.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        &librarian,
        Some(json!({"score": 10})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &librarian,
        Some(json!({"title": "Sneaky"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Resubmitting clears the grade.
    let (status, resubmitted) = send(
        Method::PUT,
        &submit_uri,
        &frank_token,
        Some(json!({"text_response": "A better essay."})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resubmitted}");
    let (status, own) = send(
        Method::GET,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        &frank_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        own["score"],
        Value::Null,
        "resubmission cleared the grade: {own}"
    );
    assert_eq!(own["text_response"], "A better essay.");

    // Late policy: a past due date that refuses late work.
    let (status, closed) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({
            "title": "Quiz prep", "due_at": "2020-01-01T00:00:00Z", "allow_late": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{closed}");
    let closed_id = text(&closed["id"]);
    let (status, refused) = send(
        Method::PUT,
        &format!("/v1/assignments/{closed_id}/submissions/me"),
        &frank_token,
        Some(json!({"text_response": "Too late"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // A past due date that does allow late work.
    let (status, open_late) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({
            "title": "Reading log", "due_at": "2020-01-01T00:00:00Z", "allow_late": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{open_late}");
    let open_late_id = text(&open_late["id"]);
    let (status, late_submission) = send(
        Method::PUT,
        &format!("/v1/assignments/{open_late_id}/submissions/me"),
        &frank_token,
        Some(json!({"text_response": "Sorry, late"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{late_submission}");
    assert_eq!(late_submission["late"], true);

    // Neither text nor a file.
    let (status, empty) = send(
        Method::PUT,
        &format!("/v1/assignments/{open_late_id}/submissions/me"),
        &frank_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{empty}");

    // File submission, uploaded to real MinIO, then downloaded by both the
    // student and the grading owner.
    let (status, file_submission) = send(
        Method::PUT,
        &submit_uri,
        &frank_token,
        Some(json!({
            "text_response": "See attached",
            "file_name": "essay.txt", "content_type": "text/plain", "file_size": 9
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{file_submission}");
    let upload_url = file_submission["upload_url"]
        .as_str()
        .expect("upload url")
        .to_owned();
    let bytes = b"hi frank!".to_vec();
    let put_bytes = bytes.clone();
    let put_url = upload_url.clone();
    let upload = tokio::task::spawn_blocking(move || {
        ureq::put(&put_url)
            .content_type("text/plain")
            .send(put_bytes.as_slice())
    })
    .await
    .expect("join")
    .expect("upload succeeds");
    assert!(upload.status().is_success());

    let (status, download) = send(
        Method::GET,
        &format!("/v1/submissions/{submission_id}/download"),
        &frank_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{download}");
    let download_url = download["url"].as_str().expect("url").to_owned();
    let mut response = tokio::task::spawn_blocking(move || ureq::get(&download_url).call())
        .await
        .expect("join")
        .expect("download succeeds");
    let downloaded = response.body_mut().read_to_vec().expect("bytes");
    assert_eq!(downloaded, bytes);

    // Owner (a grader) can also download it; the librarian (no permission
    // and not the owner) can't.
    let (status, _) = send(
        Method::GET,
        &format!("/v1/submissions/{submission_id}/download"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, refused) = send(
        Method::GET,
        &format!("/v1/submissions/{submission_id}/download"),
        &librarian,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Gradebook: one row for Frank, one column per published assignment,
    // matching the grade that's actually on the (resubmitted, then
    // re-uploaded) first assignment's submission.
    let (status, regraded) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        &owner,
        Some(json!({"score": 92})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{regraded}");
    let (status, book) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/gradebook"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{book}");
    assert_eq!(book["assignments"].as_array().expect("array").len(), 3);
    let rows = book["rows"].as_array().expect("array");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["student_user_id"], frank_id);
    let essay_index = book["assignments"]
        .as_array()
        .expect("array")
        .iter()
        .position(|a| a["id"] == assignment_id)
        .expect("essay in gradebook");
    assert_eq!(rows[0]["scores"][essay_index], 92.0);

    // Deleting an assignment removes it (and its submission).
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/assignments/{closed_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        None,
    )
    .await;
    assert_eq!(list.as_array().expect("array").len(), 2);
}
