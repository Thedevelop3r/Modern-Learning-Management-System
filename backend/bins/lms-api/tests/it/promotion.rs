//! Promotion/progression rules, against real Postgres, MinIO and NATS.
//! Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

/// Logs a temporary-password account in and immediately replaces it with
/// [`PASSWORD`], returning a session token good for the rest of the test.
async fn login_and_set_password(
    lms: &axum::Router,
    host: &str,
    login: &str,
    temp_password: &str,
) -> String {
    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": login, "password": temp_password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = session["access_token"].as_str().expect("token").to_owned();
    let (status, _) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": temp_password, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": login, "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    session["access_token"].as_str().expect("token").to_owned()
}

async fn staff_with_role(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    email: &str,
    role: &str,
) -> String {
    let (status, created) = call(
        lms,
        Method::POST,
        host,
        "/v1/staff",
        Some(owner),
        Some(json!({
            "first_name": "Staff",
            "last_name": "Member",
            "email": email,
            "roles": [{"role": role, "scope_type": null, "scope_id": null}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let temp_password = created["temporary_password"]
        .as_str()
        .expect("password")
        .to_owned();
    login_and_set_password(lms, host, email, &temp_password).await
}

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// Admits a student into `program_id`, places them at `level_id`, then gives
/// them a single 3-credit-hour course of their own -- graded, in one
/// section, published -- so their resulting CGPA is exactly the grade band
/// `percent` falls into (one result, so credit-hour weighting is moot).
/// Returns `(student_user_id, token)`.
#[allow(clippy::too_many_arguments)]
async fn student_at_level(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    department_id: &str,
    program_id: &str,
    level_id: &str,
    term_id: &str,
    email: &str,
    percent: f64,
) -> (String, String) {
    let send = |method: Method, uri: &str, body: Option<Value>| {
        let (host, uri, owner) = (host.to_owned(), uri.to_owned(), owner.to_owned());
        async move { call(lms, method, &host, &uri, Some(&owner), body).await }
    };

    let code: String = email
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    let (status, course) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({
            "code": code.to_uppercase(), "title": format!("Course for {code}"),
            "department_id": department_id, "credit_hours": 3.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{course}");
    let course_id = text(&course["id"]);
    let (_, offering) = send(
        Method::POST,
        "/v1/offerings",
        Some(json!({"course_id": course_id, "term_id": term_id})),
    )
    .await;
    let offering_id = text(&offering["id"]);
    let (_, section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        Some(json!({"code": "A"})),
    )
    .await;
    let section_id = text(&section["id"]);

    let (status, admitted) = call(
        lms,
        Method::POST,
        host,
        "/v1/students",
        Some(owner),
        Some(json!({
            "first_name": "Student", "last_name": code,
            "date_of_birth": "2005-01-01", "program_id": program_id, "email": email
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let student_user_id = text(&admitted["student"]["user_id"]);
    let student_temp = text(&admitted["temporary_password"]);
    let token = login_and_set_password(lms, host, email, &student_temp).await;

    let (status, _) = call(
        lms,
        Method::PUT,
        host,
        &format!("/v1/students/{student_user_id}/level"),
        Some(owner),
        Some(json!({"level_id": level_id})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        Some(json!({"student_user_id": student_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        Some(json!({"title": "Final", "max_points": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = text(&assignment["id"]);
    let (status, _) = call(
        lms,
        Method::PUT,
        host,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        Some(&token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, my_sub) = call(
        lms,
        Method::GET,
        host,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        Some(&token),
        None,
    )
    .await;
    let submission_id = text(&my_sub["id"]);
    let (status, graded) = send(
        Method::PATCH,
        &format!("/v1/submissions/{submission_id}/grade"),
        Some(json!({"score": percent})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graded}");
    let (status, published) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/publish-results"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");

    (student_user_id, token)
}

fn outcome_for(records: &[Value], student_user_id: &str) -> String {
    records
        .iter()
        .find(|record| record["student_user_id"] == student_user_id)
        .unwrap_or_else(|| panic!("no promotion record for {student_user_id}: {records:?}"))["outcome"]
        .as_str()
        .expect("outcome")
        .to_owned()
}

#[tokio::test]
async fn students_are_evaluated_against_configurable_thresholds_and_advance_or_graduate() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("prom1", "owner@prom1.edu.pk").await;
    let lms = &env.lms;

    let (_, dept) = call(
        lms,
        Method::POST,
        &host,
        "/v1/departments",
        Some(&owner),
        Some(json!({"code": "SCI", "name": "Sciences"})),
    )
    .await;
    let department_id = text(&dept["id"]);

    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/grade-scales",
        Some(&owner),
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

    let (status, program) = call(
        lms,
        Method::POST,
        &host,
        "/v1/programs",
        Some(&owner),
        Some(
            json!({"code": "BSCS", "name": "BS Computer Science", "department_id": department_id}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{program}");
    let program_id = text(&program["id"]);

    let (status, year) = call(
        lms,
        Method::POST,
        &host,
        "/v1/academic-years",
        Some(&owner),
        Some(json!({"name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{year}");
    let year_id = text(&year["id"]);
    let (status, fall) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/academic-years/{year_id}/terms"),
        Some(&owner),
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{fall}");
    let fall_term_id = text(&fall["id"]);
    let (status, spring) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/academic-years/{year_id}/terms"),
        Some(&owner),
        Some(json!({"name": "Spring", "starts_on": "2027-01-01", "ends_on": "2027-05-31"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spring}");
    let spring_term_id = text(&spring["id"]);

    // A no-permission role can't manage levels at all.
    let nobody = staff_with_role(lms, &host, &owner, "librarian@prom1.edu.pk", "librarian").await;
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/programs/{program_id}/levels"),
        Some(&nobody),
        Some(json!({"name": "Year 1", "sequence": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, level1) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/programs/{program_id}/levels"),
        Some(&owner),
        Some(json!({"name": "Year 1", "sequence": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{level1}");
    let level1_id = text(&level1["id"]);
    let (status, level2) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/programs/{program_id}/levels"),
        Some(&owner),
        Some(json!({"name": "Year 2", "sequence": 2})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{level2}");
    let level2_id = text(&level2["id"]);

    // A duplicate sequence in the same program is rejected.
    let (status, conflict) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/programs/{program_id}/levels"),
        Some(&owner),
        Some(json!({"name": "Also Year 1", "sequence": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");

    // No rule yet -- promoting 404s with a clear reason, not a silent no-op.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/program-levels/{level1_id}/promote?term_id={fall_term_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/program-levels/{level1_id}/promotion-rule"),
        Some(&owner),
        Some(json!({
            "min_gpa_to_promote": 2.5, "min_gpa_for_distinction": 3.5, "min_gpa_for_probation": 1.5
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Four students at Year 1, one per outcome band.
    let (distinction_id, distinction_token) = student_at_level(
        lms,
        &host,
        &owner,
        &department_id,
        &program_id,
        &level1_id,
        &fall_term_id,
        "distinction@prom1.edu.pk",
        95.0,
    )
    .await;
    let (promoted_id, _) = student_at_level(
        lms,
        &host,
        &owner,
        &department_id,
        &program_id,
        &level1_id,
        &fall_term_id,
        "promoted@prom1.edu.pk",
        80.0,
    )
    .await;
    let (probation_id, _) = student_at_level(
        lms,
        &host,
        &owner,
        &department_id,
        &program_id,
        &level1_id,
        &fall_term_id,
        "probation@prom1.edu.pk",
        65.0,
    )
    .await;
    let (retained_id, _) = student_at_level(
        lms,
        &host,
        &owner,
        &department_id,
        &program_id,
        &level1_id,
        &fall_term_id,
        "retained@prom1.edu.pk",
        55.0,
    )
    .await;

    let (status, records) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/program-levels/{level1_id}/promote?term_id={fall_term_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{records}");
    let records = records.as_array().expect("array").clone();
    assert_eq!(records.len(), 4);
    assert_eq!(
        outcome_for(&records, &distinction_id),
        "promoted_with_distinction"
    );
    assert_eq!(outcome_for(&records, &promoted_id), "promoted");
    assert_eq!(outcome_for(&records, &probation_id), "probation");
    assert_eq!(outcome_for(&records, &retained_id), "retained");
    let distinction_record = records
        .iter()
        .find(|r| r["student_user_id"] == distinction_id)
        .expect("distinction record");
    assert_eq!(distinction_record["to_level_name"], "Year 2");
    assert_eq!(distinction_record["cgpa_at_evaluation"], 4.0);
    let probation_record = records
        .iter()
        .find(|r| r["student_user_id"] == probation_id)
        .expect("probation record");
    assert!(probation_record["to_level_id"].is_null());

    // Re-running the same term is a safe no-op: everyone's already decided.
    let (status, records) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/program-levels/{level1_id}/promote?term_id={fall_term_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(records.as_array().expect("array").len(), 0);

    // The promoted students actually moved; probation/retained didn't.
    let (_, distinction_student) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/students/{distinction_id}"),
        Some(&owner),
        None,
    )
    .await;
    // GET /v1/students/{id} returns a flat StudentDetail (#[serde(flatten)]
    // on its `student` field), unlike POST /v1/students's AdmittedStudent
    // wrapper, which does nest a "student" key.
    assert_eq!(distinction_student["current_level_id"], level2_id);
    let (_, probation_student) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/students/{probation_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(probation_student["current_level_id"], level1_id);

    // Both self-service and staff history views agree.
    let (status, my_history) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/promotion-history",
        Some(&distinction_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let my_history = my_history.as_array().expect("array");
    assert_eq!(my_history.len(), 1);
    assert_eq!(my_history[0]["outcome"], "promoted_with_distinction");
    let (status, staff_history) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/students/{distinction_id}/promotion-history"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(staff_history.as_array().expect("array").len(), 1);
    // No stake in this student's data at all.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/students/{distinction_id}/promotion-history"),
        Some(&nobody),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Promoting past the program's last level graduates the student instead
    // of needing a next level to move to.
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/program-levels/{level2_id}/promotion-rule"),
        Some(&owner),
        Some(json!({"min_gpa_to_promote": 0.0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, records) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/program-levels/{level2_id}/promote?term_id={spring_term_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{records}");
    let records = records.as_array().expect("array");
    // Both students Year 1 promoted into Year 2 are evaluated here.
    assert_eq!(records.len(), 2);
    for record in records {
        assert!(record["to_level_id"].is_null());
    }
    let (_, graduated_student) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/students/{distinction_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(graduated_student["status"], "graduated");

    // Deleting a level students are still placed at is blocked.
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/programs/{program_id}/levels/{level1_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}
