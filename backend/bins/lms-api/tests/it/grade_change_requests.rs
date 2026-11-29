//! Grade change requests: the single-review-step correction flow for an
//! already-published `course_results` row, against real Postgres, MinIO and
//! NATS. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use uuid::Uuid;

/// A department, one course (3 credit hours), one term with one section of
/// that course, and a student enrolled, graded and published to `score`%
/// (band `B` at 79%, per the fixed grade scale below). Returns
/// `(department_id, section_id, course_result_id, student_token)`.
async fn published_result(
    env: &TestEnv,
    host: &str,
    owner: &str,
    score: f64,
) -> (String, String, String, String) {
    let lms = &env.lms;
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
    let student_user_id = admitted["student"]["user_id"]
        .as_str()
        .expect("user id")
        .to_owned();
    let student_token = login_and_set_password(lms, host, &student_username, &student_temp).await;

    let (status, _) = call(
        lms,
        Method::POST,
        host,
        &format!("/v1/sections/{section_id}/enrollments"),
        Some(owner),
        Some(json!({"student_user_id": student_user_id})),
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

    let (status, published) = call(
        lms,
        Method::POST,
        host,
        &format!("/v1/sections/{section_id}/publish-results"),
        Some(owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let rows = published.as_array().expect("array");
    assert_eq!(rows.len(), 1);

    let db = env.tenant_db(host).await;
    let course_result_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM course_results WHERE section_id = $1 AND student_user_id = $2",
    )
    .bind(section_id.parse::<Uuid>().expect("section uuid"))
    .bind(student_user_id.parse::<Uuid>().expect("student uuid"))
    .fetch_one(&db)
    .await
    .expect("published course_results row");

    (
        department_id,
        section_id,
        course_result_id.to_string(),
        student_token,
    )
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

/// Creates a custom role holding exactly `permissions`, then a staff account
/// assigned that role at the given scope, returning its session token with
/// the temporary password already replaced.
async fn staff_with_permissions(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    email: &str,
    role_name: &str,
    permissions: &[&str],
    scope: Option<(&str, &str)>,
) -> String {
    let (scope_type, scope_id) = match scope {
        Some((scope_type, scope_id)) => (Some(scope_type), Some(scope_id)),
        None => (None, None),
    };
    let (status, role) = call(
        lms,
        Method::POST,
        host,
        "/v1/roles",
        Some(owner),
        Some(json!({"name": role_name, "permissions": permissions})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{role}");
    let role_key = role["key"].as_str().expect("role key").to_owned();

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
            "roles": [{"role": role_key, "scope_type": scope_type, "scope_id": scope_id}]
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

/// Creates a staff account holding the seeded system `role` at the given
/// scope (no permissions for `librarian`, matching `results_workflow.rs`).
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

#[tokio::test]
async fn grade_change_requests_enforce_review_separation_and_apply_corrections() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gcr1", "owner@gcr1.edu.pk").await;
    let lms = &env.lms;

    let (department_id, section_id, course_result_id, student_token) =
        published_result(&env, &host, &owner, 79.0).await;

    let grade_editor = staff_with_permissions(
        lms,
        &host,
        &owner,
        "editor@gcr1.edu.pk",
        "Grade Editor",
        &["grade.edit"],
        Some(("section", section_id.as_str())),
    )
    .await;
    let reviewer = staff_with_permissions(
        lms,
        &host,
        &owner,
        "reviewer@gcr1.edu.pk",
        "Result Reviewer",
        &["results.review"],
        Some(("department", department_id.as_str())),
    )
    .await;
    let publisher = staff_with_permissions(
        lms,
        &host,
        &owner,
        "publisher@gcr1.edu.pk",
        "Result Publisher",
        &["results.publish"],
        None,
    )
    .await;
    // The seeded `librarian` role carries no permissions at all.
    let nobody = staff_with_role(lms, &host, &owner, "librarian@gcr1.edu.pk", "librarian").await;

    // `GET /v1/sections/{id}/results` is how a caller finds the
    // `course_result_id` to act on in the first place -- the same three
    // permissions cover it as cover the request list itself.
    let results_url = format!("/v1/sections/{section_id}/results");
    let (status, _) = call(lms, Method::GET, &host, &results_url, Some(&nobody), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, results) = call(
        lms,
        Method::GET,
        &host,
        &results_url,
        Some(&grade_editor),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{results}");
    let results = results.as_array().expect("array");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["id"], course_result_id);
    assert_eq!(results[0]["student_name"], "Ali Raza");
    assert_eq!(results[0]["percent"], 79.0);
    assert_eq!(results[0]["band_label"], "B");
    assert_eq!(results[0]["credit_hours"], 3.0);
    let (status, _) = call(lms, Method::GET, &host, &results_url, Some(&reviewer), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        &results_url,
        Some(&publisher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let list_url = format!("/v1/course-results/{course_result_id}/grade-change-requests");
    let create_url = list_url.clone();

    // Nobody without a stake can't even see the (empty) list.
    let (status, _) = call(lms, Method::GET, &host, &list_url, Some(&nobody), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, empty) = call(
        lms,
        Method::GET,
        &host,
        &list_url,
        Some(&grade_editor),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert_eq!(empty.as_array().expect("array").len(), 0);

    // A no-permission account can't request a correction.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &create_url,
        Some(&nobody),
        Some(json!({"reason": "Marking error", "requested_percent": 95.0})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Reasons and percents are validated.
    let (status, bad_reason) = call(
        lms,
        Method::POST,
        &host,
        &create_url,
        Some(&grade_editor),
        Some(json!({"reason": "", "requested_percent": 95.0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_reason}");
    let (status, bad_percent) = call(
        lms,
        Method::POST,
        &host,
        &create_url,
        Some(&grade_editor),
        Some(json!({"reason": "Marking error on the final exam", "requested_percent": 150.0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_percent}");

    // Requesting a correction on a non-existent result 404s.
    let (status, missing) = call(
        lms,
        Method::POST,
        &host,
        &format!(
            "/v1/course-results/{}/grade-change-requests",
            Uuid::now_v7()
        ),
        Some(&grade_editor),
        Some(json!({"reason": "Marking error", "requested_percent": 95.0})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");

    // The teacher requests a correction, snapshotting the pre-change values.
    let (status, first) = call(
        lms,
        Method::POST,
        &host,
        &create_url,
        Some(&grade_editor),
        Some(json!({"reason": "Marking error on the final exam", "requested_percent": 95.0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["course_result_id"], course_result_id);
    assert_eq!(first["state"], "pending");
    assert_eq!(first["requested_percent"], 95.0);
    assert_eq!(first["previous_percent"], 79.0);
    assert_eq!(first["previous_band_label"], "B");
    assert_eq!(first["previous_grade_points"], 3.0);
    let first_id = first["id"].as_str().expect("id").to_owned();

    // A second request while one is still pending is a conflict.
    let (status, dup) = call(
        lms,
        Method::POST,
        &host,
        &create_url,
        Some(&grade_editor),
        Some(json!({"reason": "Another look", "requested_percent": 90.0})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup}");

    // Reviewers and publishers can see the pending request too.
    let (status, seen) = call(lms, Method::GET, &host, &list_url, Some(&reviewer), None).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    assert_eq!(seen.as_array().expect("array").len(), 1);

    let approve_url = format!("/v1/grade-change-requests/{first_id}/approve");
    let reject_url = format!("/v1/grade-change-requests/{first_id}/reject");

    // The requester alone (only `grade.edit`) can't approve their own
    // request -- reviewing needs a separate stakeholder.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &approve_url,
        Some(&grade_editor),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(lms, Method::POST, &host, &approve_url, Some(&nobody), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The GPA reflects the original band before any correction is applied.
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
    let terms = gpa["terms"].as_array().expect("terms");
    assert_eq!(terms.len(), 1);
    assert_eq!(terms[0]["gpa"], 3.0);

    // The reviewer (department-scoped `results.review`) approves; the
    // correction recomputes the band and grade points exactly as an
    // original publish would.
    let (status, approved) = call(
        lms,
        Method::POST,
        &host,
        &approve_url,
        Some(&reviewer),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["state"], "applied");
    assert!(approved["reviewed_by"].is_string());
    assert!(approved["reviewed_at"].is_string());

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
    assert_eq!(gpa["terms"][0]["gpa"], 4.0, "band A now, at 95%");

    // Reviewing an already-resolved request is a conflict, not a silent no-op.
    let (status, twice) = call(
        lms,
        Method::POST,
        &host,
        &approve_url,
        Some(&reviewer),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{twice}");
    let (status, twice) = call(
        lms,
        Method::POST,
        &host,
        &reject_url,
        Some(&publisher),
        Some(json!({"note": "too late"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{twice}");

    // A second request against the same (now corrected) result snapshots the
    // *current* values, not the original ones.
    let (status, second) = call(
        lms,
        Method::POST,
        &host,
        &create_url,
        Some(&grade_editor),
        Some(json!({"reason": "Actually let's double-check this one too", "requested_percent": 55.0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(second["previous_percent"], 95.0);
    assert_eq!(second["previous_band_label"], "A");
    assert_eq!(second["previous_grade_points"], 4.0);
    let second_id = second["id"].as_str().expect("id").to_owned();
    let second_reject_url = format!("/v1/grade-change-requests/{second_id}/reject");

    // Rejecting requires a non-empty note.
    let (status, no_note) = call(
        lms,
        Method::POST,
        &host,
        &second_reject_url,
        Some(&publisher),
        Some(json!({"note": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{no_note}");

    // The exam office (org-wide `results.publish`) rejects it; the result is
    // left untouched.
    let (status, rejected) = call(
        lms,
        Method::POST,
        &host,
        &second_reject_url,
        Some(&publisher),
        Some(json!({"note": "The 95% stands, no error found"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["state"], "rejected");
    assert_eq!(rejected["review_note"], "The 95% stands, no error found");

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
    assert_eq!(
        gpa["terms"][0]["gpa"], 4.0,
        "rejection leaves the result untouched"
    );

    // The list now shows both, newest first.
    let (status, all) = call(lms, Method::GET, &host, &list_url, Some(&publisher), None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    let all = all.as_array().expect("array");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0]["id"], second_id);
    assert_eq!(all[0]["state"], "rejected");
    assert_eq!(all[1]["id"], first_id);
    assert_eq!(all[1]["state"], "applied");

    // Reviewing a request that never existed 404s.
    let (status, missing) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/grade-change-requests/{}/approve", Uuid::now_v7()),
        Some(&reviewer),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
}
