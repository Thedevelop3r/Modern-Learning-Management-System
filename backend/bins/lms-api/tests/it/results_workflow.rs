//! Result publication workflow: teacher -> head of department -> exam
//! office -> publish, against real Postgres, MinIO and NATS. Requires
//! Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

/// A department, one course (3 credit hours), one term with one section of
/// that course, and a student enrolled and graded to `score`% on a single
/// assignment. Returns `(department_id, section_id, student_token)`.
async fn graded_section(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    score: f64,
) -> (String, String, String) {
    let send = |method: Method, uri: &str, body: Option<Value>| {
        let (host, uri, owner) = (host.to_owned(), uri.to_owned(), owner.to_owned());
        async move { call(lms, method, &host, &uri, Some(&owner), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        Some(json!({"code": "CS", "name": "Computer Science"})),
    )
    .await;
    let department_id = text(&cs["id"]);

    // A grade scale mapping percent to grade points, so publishing resolves
    // a band (matching `tests/calculation.rs`'s own fixture).
    let (status, _) = send(
        Method::POST,
        "/v1/grade-scales",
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
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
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
    let term_id = text(&fall["id"]);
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
        Some(json!({"code": "A"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    let section_id = text(&section["id"]);

    let (status, admitted) = call(
        lms,
        Method::POST,
        host,
        "/v1/students",
        Some(owner),
        Some(json!({"first_name": "Ali", "last_name": "Raza", "date_of_birth": "2005-01-01"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let student_username = admitted["student"]["username"]
        .as_str()
        .expect("username")
        .to_owned();
    let student_temp = admitted["temporary_password"]
        .as_str()
        .expect("password")
        .to_owned();
    let student_token = login_and_set_password(lms, host, &student_username, &student_temp).await;

    let (status, _) = call(
        lms,
        Method::POST,
        host,
        &format!("/v1/sections/{section_id}/enrollments"),
        Some(owner),
        Some(json!({"student_user_id": admitted["student"]["user_id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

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
        Some(&student_token),
        Some(json!({"text_response": "done"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, my_sub) = call(
        lms,
        Method::GET,
        host,
        &format!("/v1/assignments/{assignment_id}/submissions/me"),
        Some(&student_token),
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

    (department_id, section_id, student_token)
}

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

/// Creates a staff account holding `role` at the given scope, returning its
/// session token with the temporary password already replaced.
async fn staff_with_role(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    email: &str,
    role: &str,
    scope_type: Option<&str>,
    scope_id: Option<&str>,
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
            "roles": [{"role": role, "scope_type": scope_type, "scope_id": scope_id}]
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

#[tokio::test]
async fn results_workflow_enforces_the_approval_chain() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("res1", "owner@res1.edu.pk").await;
    let lms = &env.lms;

    let (department_id, section_id, student_token) = graded_section(lms, &host, &owner, 79.0).await;

    let teacher = staff_with_role(
        lms,
        &host,
        &owner,
        "teacher@res1.edu.pk",
        "teacher",
        Some("section"),
        Some(&section_id),
    )
    .await;
    let hod = staff_with_role(
        lms,
        &host,
        &owner,
        "hod@res1.edu.pk",
        "head_of_department",
        Some("department"),
        Some(&department_id),
    )
    .await;
    let registrar = staff_with_role(
        lms,
        &host,
        &owner,
        "registrar@res1.edu.pk",
        "registrar",
        None,
        None,
    )
    .await;
    // The seeded `librarian` role carries no permissions at all.
    let nobody = staff_with_role(
        lms,
        &host,
        &owner,
        "librarian@res1.edu.pk",
        "librarian",
        None,
        None,
    )
    .await;

    let status_url = format!("/v1/sections/{section_id}/results/status");
    let submit_url = format!("/v1/sections/{section_id}/results/submit");
    let approve_url = format!("/v1/sections/{section_id}/results/approve");
    let return_url = format!("/v1/sections/{section_id}/results/return");
    let publish_url = format!("/v1/sections/{section_id}/results/publish");

    // A section with nothing submitted is simply `draft`.
    let (status, initial) = call(lms, Method::GET, &host, &status_url, Some(&teacher), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(initial["state"], "draft");
    assert!(initial["submitted_by_name"].is_null());

    // Nobody without a stake can even see the status.
    let (status, _) = call(lms, Method::GET, &host, &status_url, Some(&nobody), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Only the HOD/exam office can approve or publish before anything's
    // submitted, and a student can't touch any of it.
    let (status, _) = call(lms, Method::POST, &host, &approve_url, Some(&teacher), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &publish_url,
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(lms, Method::POST, &host, &publish_url, Some(&hod), None).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the HOD can't publish, only approve"
    );

    // The registrar can't publish before it's even been submitted.
    let (status, premature) = call(
        lms,
        Method::POST,
        &host,
        &publish_url,
        Some(&registrar),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{premature}");

    // The teacher submits.
    let (status, submitted) =
        call(lms, Method::POST, &host, &submit_url, Some(&teacher), None).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["state"], "submitted");
    assert_eq!(submitted["section_id"], section_id);
    assert_eq!(submitted["submitted_by_name"], "Staff Member");

    // Submitting twice in a row is a conflict, not a silent no-op.
    let (status, again) = call(lms, Method::POST, &host, &submit_url, Some(&teacher), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");

    // A no-permission account still can't approve it.
    let (status, _) = call(lms, Method::POST, &host, &approve_url, Some(&nobody), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Nor can the exam office publish before the HOD has approved.
    let (status, too_soon) = call(
        lms,
        Method::POST,
        &host,
        &publish_url,
        Some(&registrar),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{too_soon}");

    // The HOD returns it once, with a note, before approving it the second
    // time around — exercising the "sent back for fixes" path.
    let (status, returned) = call(
        lms,
        Method::POST,
        &host,
        &return_url,
        Some(&hod),
        Some(json!({"note": "Please double-check the final scores"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{returned}");
    assert_eq!(returned["state"], "returned");
    assert_eq!(
        returned["review_note"],
        "Please double-check the final scores"
    );
    // `reviewed_by`/`reviewed_by_name` cover both an approval and a return
    // (whoever most recently reviewed it) — the HOD's here.
    assert_eq!(returned["reviewed_by_name"], "Staff Member");

    // `returned` is eligible for resubmission, same as `draft`.
    let (status, _) = call(lms, Method::POST, &host, &submit_url, Some(&teacher), None).await;
    assert_eq!(status, StatusCode::OK, "resubmitting after a return works");

    // A whitespace-only note is rejected, whatever the current state.
    let (status, bad_note) = call(
        lms,
        Method::POST,
        &host,
        &return_url,
        Some(&hod),
        Some(json!({"note": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_note}");

    // Now approve it for real.
    let (status, approved) = call(lms, Method::POST, &host, &approve_url, Some(&hod), None).await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["state"], "hod_approved");
    assert_eq!(approved["reviewed_by_name"], "Staff Member");

    // The HOD can't approve it a second time.
    let (status, twice) = call(lms, Method::POST, &host, &approve_url, Some(&hod), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{twice}");

    // Now the exam office can send it back too, catching something the
    // department missed — the HOD alone can no longer touch it at this
    // stage (only `results.publish` covers a `hod_approved` return).
    let (status, forbidden) = call(
        lms,
        Method::POST,
        &host,
        &return_url,
        Some(&hod),
        Some(json!({"note": "not your stage"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");
    let (status, bounced) = call(
        lms,
        Method::POST,
        &host,
        &return_url,
        Some(&registrar),
        Some(json!({"note": "One more check needed"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bounced}");
    assert_eq!(bounced["state"], "returned");

    // Resubmit and walk it all the way to a real publish this time.
    call(lms, Method::POST, &host, &submit_url, Some(&teacher), None).await;
    let (status, _) = call(lms, Method::POST, &host, &approve_url, Some(&hod), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, published) = call(
        lms,
        Method::POST,
        &host,
        &publish_url,
        Some(&registrar),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let rows = published.as_array().expect("array");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["band_label"], "B");
    assert_eq!(rows[0]["credit_hours"], 3.0);

    let (status, final_status) =
        call(lms, Method::GET, &host, &status_url, Some(&registrar), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(final_status["state"], "published");
    assert!(final_status["published_by"].is_string());
    assert_eq!(final_status["published_by_name"], "Staff Member");
    assert!(final_status["published_at"].is_string());

    // Published is terminal for this workflow: no more submitting, approving,
    // returning or re-publishing (grade change requests are a separate,
    // not-yet-built PLAN bullet, not a reopen of this same flow).
    let (status, _) = call(lms, Method::POST, &host, &submit_url, Some(&teacher), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(lms, Method::POST, &host, &approve_url, Some(&hod), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &return_url,
        Some(&registrar),
        Some(json!({"note": "too late"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &publish_url,
        Some(&registrar),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // And the student can now see their own GPA reflecting the published result.
    let (status, gpa) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/gpa",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{gpa}");
    assert_eq!(gpa["terms"].as_array().expect("terms").len(), 1);
}
