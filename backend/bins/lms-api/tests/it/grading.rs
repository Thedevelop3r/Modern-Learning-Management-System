//! Grade scales, assessment categories and the weighted gradebook — against
//! real Postgres, MinIO and NATS. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

/// Structure, a term, an offering and one section a test can assign work to.
/// Returns `(section_id, department_id, term_id)`.
async fn make_section(lms: &axum::Router, host: &str, owner: &str) -> (String, String, String) {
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
    (text(&section["id"]), cs_id, term_id)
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

fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 0.01, "expected {b}, got {a}");
}

#[tokio::test]
async fn grade_scales_and_weighted_gradebook() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps4", "owner@gps4.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (section_id, department_id, _term_id) = make_section(lms, &host, &owner).await;
    let (_, alice_token) = enrolled_student(lms, &host, &owner, "Alice", &section_id).await;
    let (_, bob_token) = enrolled_student(lms, &host, &owner, "Bob", &section_id).await;

    // A no-permission role (an enrolled student) can't manage grade scales or categories.
    let (status, refused) = send(Method::GET, "/v1/grade-scales", &alice_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/categories"),
        &alice_token,
        Some(json!({"name": "Homework", "weight_percent": 30})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Overlapping bands are rejected.
    let (status, bad) = send(
        Method::POST,
        "/v1/grade-scales",
        &owner,
        Some(json!({
            "name": "Broken", "is_default": false,
            "bands": [
                {"min_percent": 0, "max_percent": 70, "label": "F"},
                {"min_percent": 60, "max_percent": 100, "label": "P"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");

    // A real percentage scale, made the default.
    let (status, scale) = send(
        Method::POST,
        "/v1/grade-scales",
        &owner,
        Some(json!({
            "name": "Percentage", "is_default": true,
            "bands": [
                {"min_percent": 0, "max_percent": 59.99, "label": "F", "is_passing": false, "grade_points": 0.0},
                {"min_percent": 60, "max_percent": 74.99, "label": "C", "grade_points": 2.0},
                {"min_percent": 75, "max_percent": 89.99, "label": "B", "grade_points": 3.0},
                {"min_percent": 90, "max_percent": 100, "label": "A", "grade_points": 4.0}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{scale}");
    let scale_id = text(&scale["id"]);
    assert_eq!(scale["bands"].as_array().expect("bands").len(), 4);

    // Name conflicts are a 409, not a 500.
    let (status, conflict) = send(
        Method::POST,
        "/v1/grade-scales",
        &owner,
        Some(json!({
            "name": "Percentage", "is_default": false,
            "bands": [{"min_percent": 0, "max_percent": 100, "label": "X"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");

    // Two weighted categories, one with a drop-lowest.
    let (status, homework) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/categories"),
        &owner,
        Some(json!({"name": "Homework", "weight_percent": 30, "drop_lowest": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{homework}");
    let homework_id = text(&homework["id"]);
    let (status, exams) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/categories"),
        &owner,
        Some(json!({"name": "Exams", "weight_percent": 70})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{exams}");
    let exams_id = text(&exams["id"]);

    // A category from nowhere is a validation error, not a 500.
    let (status, bad_category) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({
            "title": "Bad", "max_points": 10,
            "category_id": "00000000-0000-0000-0000-000000000000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_category}");

    // Two homework items (one category, drop-lowest 1) and one exam.
    let (status, hw1) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "HW1", "max_points": 10, "category_id": homework_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{hw1}");
    let hw1_id = text(&hw1["id"]);
    let (status, hw2) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "HW2", "max_points": 10, "category_id": homework_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{hw2}");
    let hw2_id = text(&hw2["id"]);
    let (status, midterm) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "Midterm", "max_points": 100, "category_id": exams_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{midterm}");
    let midterm_id = text(&midterm["id"]);

    // Alice: HW1 50%, HW2 100% (drop HW1) -> Homework 100%; Midterm 70% ->
    // weighted (100*30 + 70*70) / 100 = 79.0 -> band B.
    let (_, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/assignments/{hw1_id}/submissions/me"),
        Some(&alice_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    let (_, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/assignments/{hw2_id}/submissions/me"),
        Some(&alice_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    let (_, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/assignments/{midterm_id}/submissions/me"),
        Some(&alice_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    // Bob: HW1 20%, HW2 80% (drop HW1) -> Homework 80%; Midterm 50% ->
    // weighted (80*30 + 50*70) / 100 = 59.0 -> band F.
    let (_, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/assignments/{hw1_id}/submissions/me"),
        Some(&bob_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    let (_, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/assignments/{hw2_id}/submissions/me"),
        Some(&bob_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    let (_, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/assignments/{midterm_id}/submissions/me"),
        Some(&bob_token),
        Some(json!({"text_response": "done"})),
    )
    .await;

    let grade = |assignment_id: &str, student_token: &str, score: f64| {
        let assignment_id = assignment_id.to_owned();
        let student_token = student_token.to_owned();
        let owner = owner.clone();
        let host = host.clone();
        async move {
            let (_, my_sub) = call(
                lms,
                Method::GET,
                &host,
                &format!("/v1/assignments/{assignment_id}/submissions/me"),
                Some(&student_token),
                None,
            )
            .await;
            let submission_id = my_sub["id"].as_str().expect("submission id").to_owned();
            let (status, graded) = call(
                lms,
                Method::PATCH,
                &host,
                &format!("/v1/submissions/{submission_id}/grade"),
                Some(&owner),
                Some(json!({"score": score})),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{graded}");
        }
    };
    grade(&hw1_id, &alice_token, 5.0).await;
    grade(&hw2_id, &alice_token, 10.0).await;
    grade(&midterm_id, &alice_token, 70.0).await;
    grade(&hw1_id, &bob_token, 2.0).await;
    grade(&hw2_id, &bob_token, 8.0).await;
    grade(&midterm_id, &bob_token, 50.0).await;

    let (status, weighted) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/gradebook/weighted"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{weighted}");
    let categories = weighted["categories"].as_array().expect("categories");
    assert_eq!(categories.len(), 2);
    let rows = weighted["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 2);
    let by_name = |name: &str| -> &Value {
        rows.iter()
            .find(|row| {
                row["display_name"]
                    .as_str()
                    .expect("name")
                    .starts_with(name)
            })
            .unwrap_or_else(|| panic!("no row for {name}"))
    };
    let alice = by_name("Alice");
    approx(alice["final_percent"].as_f64().expect("percent"), 79.0);
    assert_eq!(alice["band"]["label"].as_str(), Some("B"));
    let bob = by_name("Bob");
    approx(bob["final_percent"].as_f64().expect("percent"), 59.0);
    assert_eq!(bob["band"]["label"].as_str(), Some("F"));
    assert_eq!(bob["band"]["is_passing"].as_bool(), Some(false));

    // Department override: assign, see it, clear it.
    let (status, set) = send(
        Method::PUT,
        "/v1/grade-scale-assignments",
        &owner,
        Some(json!({
            "scope_type": "department", "scope_id": department_id, "grade_scale_id": scale_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    let (status, listed) = send(Method::GET, "/v1/grade-scale-assignments", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed.as_array().expect("list").len(), 1);

    // A scale still referenced by an override can't be deleted.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/grade-scales/{scale_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/grade-scale-assignments/department/{department_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Deleting a category used by an assignment un-categorises it instead
    // of failing.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/categories/{homework_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, after) = send(
        Method::GET,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    let hw1_after = after
        .as_array()
        .expect("assignments")
        .iter()
        .find(|a| a["id"].as_str() == Some(hw1_id.as_str()))
        .expect("hw1");
    assert!(hw1_after["category_id"].is_null());

    // The override was cleared above, so the scale can be deleted now.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/grade-scales/{scale_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let _ = exams_id;
}

#[tokio::test]
async fn a_term_override_outranks_a_department_override() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps5", "owner@gps5.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (section_id, department_id, term_id) = make_section(lms, &host, &owner).await;
    let (_, alice_token) = enrolled_student(lms, &host, &owner, "Alice", &section_id).await;

    let make_scale = |name: &'static str, label: &'static str| {
        let owner = owner.clone();
        async move {
            let (status, scale) = send(
                Method::POST,
                "/v1/grade-scales",
                &owner,
                Some(json!({
                    "name": name, "is_default": name == "Default",
                    "bands": [{"min_percent": 0, "max_percent": 100, "label": label}]
                })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{scale}");
            text(&scale["id"])
        }
    };
    let default_scale = make_scale("Default", "DefaultBand").await;
    let department_scale = make_scale("DeptScale", "DeptBand").await;
    let term_scale = make_scale("TermScale", "TermBand").await;

    // One ungrouped, ungraded-until-now assignment so a final_percent exists
    // at all -- category weighting itself is already covered by the other
    // test in this file.
    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        &owner,
        Some(json!({"title": "Quiz", "max_points": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = text(&assignment["id"]);
    let (_, submission) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        Some(&alice_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    let submission_id = text(&submission["id"]);
    let (status, graded) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        &owner,
        Some(json!({"score": 75})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graded}");

    let band_label = || {
        let host = host.clone();
        let owner = owner.clone();
        let section_id = section_id.clone();
        async move {
            let (status, weighted) = call(
                lms,
                Method::GET,
                &host,
                &format!("/v1/sections/{section_id}/gradebook/weighted"),
                Some(&owner),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{weighted}");
            weighted["rows"][0]["band"]["label"]
                .as_str()
                .map(str::to_owned)
        }
    };

    // No override yet: the organisation's default scale.
    assert_eq!(band_label().await, Some("DefaultBand".to_owned()));

    // A department override outranks the default.
    let (status, set) = send(
        Method::PUT,
        "/v1/grade-scale-assignments",
        &owner,
        Some(json!({
            "scope_type": "department", "scope_id": department_id, "grade_scale_id": department_scale
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    assert_eq!(band_label().await, Some("DeptBand".to_owned()));

    // Validation and permissions on the term scope, mirroring the
    // department/program ones.
    let (status, unknown_term) = send(
        Method::PUT,
        "/v1/grade-scale-assignments",
        &owner,
        Some(json!({
            "scope_type": "term", "scope_id": "00000000-0000-0000-0000-000000000000",
            "grade_scale_id": term_scale
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{unknown_term}");
    let librarian = env
        .user_with_role(&host, "lib@gps5.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::PUT,
        "/v1/grade-scale-assignments",
        &librarian,
        Some(json!({
            "scope_type": "term", "scope_id": term_id, "grade_scale_id": term_scale
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // A term override outranks the department override.
    let (status, set) = send(
        Method::PUT,
        "/v1/grade-scale-assignments",
        &owner,
        Some(json!({
            "scope_type": "term", "scope_id": term_id, "grade_scale_id": term_scale
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    assert_eq!(band_label().await, Some("TermBand".to_owned()));

    // A calculation-formula override doesn't support the term scope, even
    // though it shares the same `ScaleScope` type.
    let (status, refused) = send(
        Method::PUT,
        "/v1/calculation-formula-assignments",
        &owner,
        Some(json!({
            "scope_type": "term", "scope_id": term_id,
            "calculation_formula_id": "00000000-0000-0000-0000-000000000000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // Clearing the term override falls back to the department one.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/grade-scale-assignments/term/{term_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(band_label().await, Some("DeptBand".to_owned()));

    let _ = default_scale;
}
