//! Rubric-structured grading and annotated feedback on assignment
//! submissions (`rubrics.rs`, plus the annotation endpoints living in
//! `coursework.rs`) — against real Postgres, MinIO and NATS. Requires
//! Docker.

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
async fn a_rubric_replaces_plain_scoring_and_locks_once_used() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("rub1", "owner@rub1.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let section_id = make_section(lms, &host, &owner).await;
    let (_, frank_token) = enrolled_student(lms, &host, &owner, "Frank", &section_id).await;

    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "Essay 1", "max_points": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = text(&assignment["id"]);
    let rubric_uri = format!("/v1/assignments/{assignment_id}/rubric");

    // No rubric yet.
    let (status, none) = send(Method::GET, &rubric_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(none, Value::Null);

    // Validation: no criteria, a non-positive max_points.
    let (status, empty) = send(
        Method::PUT,
        &rubric_uri,
        &owner,
        Some(json!({"title": "Essay rubric", "criteria": []})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{empty}");
    let (status, bad_points) = send(
        Method::PUT,
        &rubric_uri,
        &owner,
        Some(json!({
            "title": "Essay rubric",
            "criteria": [{"title": "Grammar", "max_points": 0}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_points}");

    // A no-permission role can't create one.
    let librarian = env
        .user_with_role(&host, "lib@rub1.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::PUT,
        &rubric_uri,
        &librarian,
        Some(json!({
            "title": "Essay rubric",
            "criteria": [{"title": "Grammar", "max_points": 20}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Create it: two criteria summing to 70 -- the assignment's own
    // max_points follows.
    let (status, rubric) = send(
        Method::PUT,
        &rubric_uri,
        &owner,
        Some(json!({
            "title": "Essay rubric",
            "criteria": [
                {"title": "Grammar", "description": "Spelling and punctuation", "max_points": 20},
                {"title": "Argument", "max_points": 50}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rubric}");
    let criteria = rubric["criteria"].as_array().expect("array");
    assert_eq!(criteria.len(), 2);
    let grammar_id = text(&criteria[0]["id"]);
    let argument_id = text(&criteria[1]["id"]);
    // No direct GET /v1/assignments/{id} route exists; read the
    // assignment's current max_points back off the section's own list.
    let (_, list) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        None,
    )
    .await;
    let listed = list.as_array().expect("array")[0].clone();
    assert_eq!(listed["max_points"], 70.0, "{listed}");

    // The enrolled student can see the rubric too (so they know how
    // they'll be graded), a stranger can't.
    let (status, seen) = send(Method::GET, &rubric_uri, &frank_token, None).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    assert!(seen["criteria"].is_array());

    // Student submits.
    let (status, submission) = send(
        Method::PUT,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        &frank_token,
        Some(json!({"text_response": "Here is my essay."})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{submission}");
    let submission_id = text(&submission["id"]);
    let scores_uri = format!("/v1/submissions/{submission_id}/rubric-scores");

    // The plain grading endpoint refuses once a rubric exists.
    let (status, refused) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        &owner,
        Some(json!({"score": 50})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // Rubric-score validation: wrong count, unknown criterion, duplicate,
    // out of range.
    let (status, wrong_count) = send(
        Method::PUT,
        &scores_uri,
        &owner,
        Some(json!({"scores": [{"criterion_id": grammar_id, "points": 15}]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{wrong_count}");
    let (status, unknown) = send(
        Method::PUT,
        &scores_uri,
        &owner,
        Some(json!({"scores": [
            {"criterion_id": grammar_id, "points": 15},
            {"criterion_id": "00000000-0000-0000-0000-000000000000", "points": 10}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{unknown}");
    let (status, duplicate) = send(
        Method::PUT,
        &scores_uri,
        &owner,
        Some(json!({"scores": [
            {"criterion_id": grammar_id, "points": 15},
            {"criterion_id": grammar_id, "points": 10}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{duplicate}");
    let (status, out_of_range) = send(
        Method::PUT,
        &scores_uri,
        &owner,
        Some(json!({"scores": [
            {"criterion_id": grammar_id, "points": 25},
            {"criterion_id": argument_id, "points": 40}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{out_of_range}");

    // A no-permission role can't grade either.
    let (status, refused) = send(
        Method::PUT,
        &scores_uri,
        &librarian,
        Some(json!({"scores": [
            {"criterion_id": grammar_id, "points": 15},
            {"criterion_id": argument_id, "points": 40}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // A real grade: 18/20 + 45/50 = 63, with a per-criterion comment and an
    // overall summary comment.
    let (status, graded) = send(
        Method::PUT,
        &scores_uri,
        &owner,
        Some(json!({
            "scores": [
                {"criterion_id": grammar_id, "points": 18, "comment": "One typo"},
                {"criterion_id": argument_id, "points": 45}
            ],
            "feedback": "Solid overall"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graded}");
    assert_eq!(graded["score"], 63.0);
    assert_eq!(graded["feedback"], "Solid overall");

    let (status, breakdown) = send(Method::GET, &scores_uri, &frank_token, None).await;
    assert_eq!(status, StatusCode::OK, "{breakdown}");
    let breakdown = breakdown.as_array().expect("array");
    assert_eq!(breakdown.len(), 2);
    let grammar_score = breakdown
        .iter()
        .find(|c| c["criterion_id"] == grammar_id)
        .expect("grammar score");
    assert_eq!(grammar_score["points"], 18.0);
    assert_eq!(grammar_score["comment"], "One typo");

    // The rubric is now locked: editing or deleting it is refused.
    let (status, locked_edit) = send(
        Method::PUT,
        &rubric_uri,
        &owner,
        Some(json!({
            "title": "Essay rubric v2",
            "criteria": [{"title": "Grammar", "max_points": 20}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{locked_edit}");
    let (status, locked_delete) = send(Method::DELETE, &rubric_uri, &owner, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{locked_delete}");

    // Resubmitting clears the rubric score (and the breakdown with it), the
    // same way it already clears a plain score.
    let (status, resubmitted) = send(
        Method::PUT,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        &frank_token,
        Some(json!({"text_response": "A better essay."})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resubmitted}");
    assert_eq!(resubmitted["score"], Value::Null);
    let (status, cleared) = send(Method::GET, &scores_uri, &frank_token, None).await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared.as_array().expect("array").len(), 0);
}

#[tokio::test]
async fn annotations_are_anchored_comments_on_a_submission() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("rub2", "owner@rub2.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let section_id = make_section(lms, &host, &owner).await;
    let (_, frank_token) = enrolled_student(lms, &host, &owner, "Frank", &section_id).await;
    let (_, grace_token) = enrolled_student(lms, &host, &owner, "Grace", &section_id).await;

    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "Essay 1", "max_points": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = text(&assignment["id"]);
    let (status, submission) = send(
        Method::PUT,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        &frank_token,
        Some(json!({"text_response": "Line one.\nLine two.\nLine three."})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{submission}");
    let submission_id = text(&submission["id"]);
    let annotations_uri = format!("/v1/submissions/{submission_id}/annotations");

    // Validation.
    let (status, blank) = send(
        Method::POST,
        &annotations_uri,
        &owner,
        Some(json!({"anchor": "", "body": "Nice"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{blank}");

    // A student can't leave annotations on their own submission.
    let (status, refused) = send(
        Method::POST,
        &annotations_uri,
        &frank_token,
        Some(json!({"anchor": "line-1", "body": "A student's own note"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // The grader leaves two anchored comments.
    let (status, first) = send(
        Method::POST,
        &annotations_uri,
        &owner,
        Some(json!({"anchor": "line-1", "body": "Good opening"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let first_id = text(&first["id"]);
    let (status, second) = send(
        Method::POST,
        &annotations_uri,
        &owner,
        Some(json!({"anchor": "line-3", "body": "Weak conclusion"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");

    // The submitting student sees both, in order.
    let (status, list) = send(Method::GET, &annotations_uri, &frank_token, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let list = list.as_array().expect("array");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["anchor"], "line-1");
    assert_eq!(list[1]["anchor"], "line-3");

    // A classmate who isn't the submitting student and isn't a grader can't
    // see them.
    let (status, refused) = send(Method::GET, &annotations_uri, &grace_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Deleting one leaves the other.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/annotations/{first_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, remaining) = send(Method::GET, &annotations_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{remaining}");
    assert_eq!(remaining.as_array().expect("array").len(), 1);
}
