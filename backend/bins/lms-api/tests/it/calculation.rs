//! Calculation formulas: term GPA, CGPA with credit hours, repeated-course
//! policies, rounding and grace marks — against real Postgres, MinIO and
//! NATS. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn approx(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 0.005, "{actual} != {expected}");
}

/// Structure with a 3-credit-hour course and two terms, each with its own
/// offering and section of that same course (so a student can "retake" it).
/// Returns `(department_id, course_id, term1_id, section1_id, term2_id, section2_id)`.
async fn make_structure(
    lms: &axum::Router,
    host: &str,
    owner: &str,
) -> (String, String, String, String, String, String) {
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
    let (status, course) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({
            "code": "CS101", "title": "Programming Fundamentals",
            "department_id": cs_id, "credit_hours": 3.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{course}");
    assert_eq!(course["credit_hours"], 3.0);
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
    let (_, fall) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term1_id = text(&fall["id"]);
    let (_, spring) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        Some(json!({"name": "Spring", "starts_on": "2027-01-01", "ends_on": "2027-05-31"})),
    )
    .await;
    let term2_id = text(&spring["id"]);

    let (_, offering1) = send(
        Method::POST,
        "/v1/offerings",
        Some(json!({"course_id": course_id, "term_id": term1_id})),
    )
    .await;
    let offering1_id = text(&offering1["id"]);
    let (status, section1) = send(
        Method::POST,
        &format!("/v1/offerings/{offering1_id}/sections"),
        Some(json!({"code": "A", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section1}");

    let (_, offering2) = send(
        Method::POST,
        "/v1/offerings",
        Some(json!({"course_id": course_id, "term_id": term2_id})),
    )
    .await;
    let offering2_id = text(&offering2["id"]);
    let (status, section2) = send(
        Method::POST,
        &format!("/v1/offerings/{offering2_id}/sections"),
        Some(json!({"code": "A", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section2}");

    (
        cs_id,
        course_id,
        term1_id,
        text(&section1["id"]),
        term2_id,
        text(&section2["id"]),
    )
}

/// Admits an adult student, enrols them in `section_id`. Returns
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
        Some(json!({"first_name": first, "last_name": "Test", "date_of_birth": "2000-01-01"})),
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

    (user_id, token)
}

/// Grades a student's own single ungraded assignment in a section to a
/// percent of `max_points` equal to `score`, via a plain text submission.
async fn grade_only_assignment(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    section_id: &str,
    student_token: &str,
    score: f64,
) {
    let (status, assignment) = call(
        lms,
        Method::POST,
        host,
        &format!("/v1/sections/{section_id}/assignments"),
        Some(owner),
        Some(json!({"title": "Final", "max_points": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = assignment["id"].as_str().expect("id").to_owned();

    let (status, _) = call(
        lms,
        Method::PUT,
        host,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        Some(student_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, my_sub) = call(
        lms,
        Method::GET,
        host,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        Some(student_token),
        None,
    )
    .await;
    let submission_id = my_sub["id"].as_str().expect("submission id").to_owned();
    let (status, graded) = call(
        lms,
        Method::PATCH,
        host,
        &format!("/v1/submissions/{submission_id}/grade"),
        Some(owner),
        Some(json!({"score": score})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graded}");
}

#[tokio::test]
async fn formulas_publish_locked_results_and_drive_gpa_and_cgpa() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps7", "owner@gps7.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (dept_id, _course_id, term1_id, section1_id, term2_id, section2_id) =
        make_structure(lms, &host, &owner).await;

    // A student can't manage formulas or publish results.
    let (alice_id, alice_token) = enrolled_student(lms, &host, &owner, "Alice", &section1_id).await;
    let (status, refused) = send(
        Method::POST,
        "/v1/calculation-formulas",
        &alice_token,
        Some(json!({
            "name": "x", "formula": "band_grade_points",
            "repeated_course_policy": "best", "rounding_mode": "nearest"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/sections/{section1_id}/publish-results"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // A formula that doesn't evaluate to a number is rejected before it's
    // saved, not discovered later at publish time.
    let (status, bad) = send(
        Method::POST,
        "/v1/calculation-formulas",
        &owner,
        Some(json!({
            "name": "Broken", "formula": "percent > 50",
            "repeated_course_policy": "best", "rounding_mode": "nearest"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");

    // Preview against fixed sample data, before ever saving anything.
    let (status, preview) = send(
        Method::POST,
        "/v1/calculation-formulas/preview",
        &owner,
        Some(json!({"formula": "band_grade_points + grace_marks", "grace_marks": 0.5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    approx(preview["result"].as_f64().expect("result"), 3.8);

    // The default formula: pass the band's own grade points straight
    // through (no grace marks), best-of on repeats, round to 2dp.
    let (status, formula) = send(
        Method::POST,
        "/v1/calculation-formulas",
        &owner,
        Some(json!({
            "name": "Standard", "is_default": true,
            "formula": "band_grade_points + grace_marks", "grace_marks": 0,
            "repeated_course_policy": "best", "rounding_mode": "nearest", "decimal_places": 2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{formula}");

    // A name conflict is a 409.
    let (status, conflict) = send(
        Method::POST,
        "/v1/calculation-formulas",
        &owner,
        Some(json!({
            "name": "Standard", "formula": "band_grade_points",
            "repeated_course_policy": "best", "rounding_mode": "nearest"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");

    // A grade scale mapping the section's percent to grade points.
    let (status, _) = send(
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
    assert_eq!(status, StatusCode::CREATED);

    // Term 1: Alice scores 79 -> band B (3.0 grade points).
    grade_only_assignment(lms, &host, &owner, &section1_id, &alice_token, 79.0).await;
    let (status, published) = send(
        Method::POST,
        &format!("/v1/sections/{section1_id}/publish-results"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let rows = published.as_array().expect("array");
    assert_eq!(rows.len(), 1, "{published}");
    assert_eq!(rows[0]["student_user_id"], alice_id);
    approx(rows[0]["percent"].as_f64().expect("percent"), 79.0);
    assert_eq!(rows[0]["band_label"], "B");
    approx(rows[0]["grade_points"].as_f64().expect("points"), 3.0);
    approx(rows[0]["credit_hours"].as_f64().expect("credit"), 3.0);

    // Term 1 GPA is visible to the student themselves...
    let (status, my_gpa) = send(Method::GET, "/v1/me/gpa", &alice_token, None).await;
    assert_eq!(status, StatusCode::OK, "{my_gpa}");
    let terms = my_gpa["terms"].as_array().expect("terms");
    assert_eq!(terms.len(), 1);
    assert_eq!(terms[0]["term_id"], term1_id);
    approx(terms[0]["gpa"].as_f64().expect("gpa"), 3.0);
    approx(terms[0]["credit_hours"].as_f64().expect("credit"), 3.0);
    approx(my_gpa["cgpa"].as_f64().expect("cgpa"), 3.0);
    approx(my_gpa["total_credit_hours"].as_f64().expect("credit"), 3.0);

    // ...and to staff, but only with user.view or student.admit.
    let (status, staff_view) = send(
        Method::GET,
        &format!("/v1/students/{alice_id}/gpa"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staff_view}");
    approx(staff_view["cgpa"].as_f64().expect("cgpa"), 3.0);

    let librarian = env
        .user_with_role(&host, "lib@gps7.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::GET,
        &format!("/v1/students/{alice_id}/gpa"),
        &librarian,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Term 2: Alice retakes the same course and scores 95 -> band A (4.0).
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section2_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": alice_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    grade_only_assignment(lms, &host, &owner, &section2_id, &alice_token, 95.0).await;
    let (status, published2) = send(
        Method::POST,
        &format!("/v1/sections/{section2_id}/publish-results"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published2}");
    approx(
        published2.as_array().expect("array")[0]["grade_points"]
            .as_f64()
            .expect("points"),
        4.0,
    );

    let (status, gpa) = send(Method::GET, "/v1/me/gpa", &alice_token, None).await;
    assert_eq!(status, StatusCode::OK, "{gpa}");
    let terms = gpa["terms"].as_array().expect("terms");
    assert_eq!(terms.len(), 2, "{gpa}");
    let term_gpa = |term_id: &str| -> f64 {
        terms
            .iter()
            .find(|term| term["term_id"] == term_id)
            .unwrap_or_else(|| panic!("no gpa for term {term_id}: {gpa}"))["gpa"]
            .as_f64()
            .expect("gpa")
    };
    approx(term_gpa(&term1_id), 3.0);
    approx(term_gpa(&term2_id), 4.0);
    // CGPA under the "best" policy: the repeated course counts once, at its
    // best attempt (4.0), not averaged with the first (3.0) or double
    // credit-weighted for having been taken twice.
    approx(gpa["cgpa"].as_f64().expect("cgpa"), 4.0);
    approx(gpa["total_credit_hours"].as_f64().expect("credit"), 3.0);

    // Republishing a section overwrites its row rather than duplicating it.
    let (status, republished) = send(
        Method::POST,
        &format!("/v1/sections/{section1_id}/publish-results"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{republished}");
    assert_eq!(republished.as_array().expect("array").len(), 1);

    // Deleting a formula still assigned to a department is refused.
    let formula_id = text(&formula["id"]);
    let (status, set) = send(
        Method::PUT,
        "/v1/calculation-formula-assignments",
        &owner,
        Some(json!({
            "scope_type": "department", "scope_id": dept_id, "calculation_formula_id": formula_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    let (status, refused_delete) = send(
        Method::DELETE,
        &format!("/v1/calculation-formulas/{formula_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused_delete}");
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/calculation-formula-assignments/department/{dept_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/calculation-formulas/{formula_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}
