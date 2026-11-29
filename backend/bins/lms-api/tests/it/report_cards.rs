//! Report cards, transcripts and their public verification endpoint,
//! against real Postgres, MinIO and NATS. Requires Docker.

use crate::common;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use tower::ServiceExt;

/// Downloads a PDF endpoint directly (bypassing `common::call`, which only
/// parses JSON bodies), returning the status, the `X-Verification-Code`
/// header (if any) and the raw response bytes.
async fn get_pdf(
    lms: &axum::Router,
    host: &str,
    uri: &str,
    token: &str,
) -> (StatusCode, Option<String>, Vec<u8>) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, host)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .expect("request");
    let response = lms.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let verification_code = response
        .headers()
        .get("x-verification-code")
        .map(|value| value.to_str().expect("ascii header").to_owned());
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body")
        .to_vec();
    (status, verification_code, bytes)
}

/// A department, one 3-credit-hour course offered in two terms (Fall then
/// Spring), one student enrolled and graded in each, and both sections
/// published: Fall at 79% (band B, 3.0 grade points), Spring at 95% (band
/// A, 4.0 grade points) — so the transcript has a real, hand-checkable
/// cumulative GPA of 3.5. Returns `(department_id, fall_term_id,
/// spring_term_id, student_user_id, student_token)`.
async fn two_term_history(
    lms: &axum::Router,
    host: &str,
    owner: &str,
) -> (String, String, String, String, String) {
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

    let (_, course1) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({
            "code": "CS101", "title": "Programming Fundamentals",
            "department_id": department_id, "credit_hours": 3.0
        })),
    )
    .await;
    let course1_id = text(&course1["id"]);
    // A distinct second course, not a repeat of the first, so both terms'
    // results count independently toward the CGPA instead of the repeated-
    // course policy collapsing them into one.
    let (_, course2) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({
            "code": "CS102", "title": "Data Structures",
            "department_id": department_id, "credit_hours": 3.0
        })),
    )
    .await;
    let course2_id = text(&course2["id"]);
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
    let fall_term_id = text(&fall["id"]);
    let (_, spring) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        Some(json!({"name": "Spring", "starts_on": "2027-01-01", "ends_on": "2027-05-31"})),
    )
    .await;
    let spring_term_id = text(&spring["id"]);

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
    let student_user_id = admitted["student"]["user_id"]
        .as_str()
        .expect("user id")
        .to_owned();
    let student_username = admitted["student"]["username"]
        .as_str()
        .expect("username")
        .to_owned();
    let student_temp = admitted["temporary_password"]
        .as_str()
        .expect("password")
        .to_owned();
    let student_token = login_and_set_password(lms, host, &student_username, &student_temp).await;

    for (term_id, course_id, score) in [
        (&fall_term_id, &course1_id, 79.0),
        (&spring_term_id, &course2_id, 95.0),
    ] {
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
    }

    (
        department_id,
        fall_term_id,
        spring_term_id,
        student_user_id,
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
async fn report_cards_and_transcripts_are_generated_and_publicly_verifiable() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("rc1", "owner@rc1.edu.pk").await;
    let lms = &env.lms;

    let (_department_id, fall_term_id, _spring_term_id, student_user_id, student_token) =
        two_term_history(lms, &host, &owner).await;

    // The student downloads their own Fall report card.
    let (status, code, bytes) = get_pdf(
        lms,
        &host,
        &format!("/v1/me/report-card/{fall_term_id}"),
        &student_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF"), "must be a PDF");
    let report_card_code = code.expect("verification code header");
    assert!(!report_card_code.is_empty());

    // A term with no published results 404s rather than returning an empty document.
    let (status, _, _) = get_pdf(
        lms,
        &host,
        "/v1/me/report-card/00000000-0000-0000-0000-000000000000",
        &student_token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The student downloads their own transcript, covering both terms.
    let (status, code, bytes) = get_pdf(lms, &host, "/v1/me/transcript", &student_token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF"));
    let transcript_code = code.expect("verification code header");
    assert_ne!(
        transcript_code, report_card_code,
        "each document gets its own verification code"
    );

    // Anyone can verify the transcript without logging in.
    let (status, verified) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/verify/{transcript_code}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert_eq!(verified["kind"], "transcript");
    assert_eq!(verified["student_name"], "Ali Raza");
    assert!(verified["term_name"].is_null());
    assert!(verified["gpa"].is_null());
    assert_eq!(verified["cgpa"], 3.5, "(3.0*3 + 4.0*3) / 6 credit hours");

    // And the report card verifies to that one term's own GPA, not the CGPA.
    let (status, verified) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/verify/{report_card_code}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert_eq!(verified["kind"], "report_card");
    assert_eq!(verified["term_name"], "Fall");
    assert_eq!(verified["gpa"], 3.0);
    assert!(verified["cgpa"].is_null());

    // An unknown code doesn't exist.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/verify/not-a-real-code",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A no-permission role can't pull another student's documents.
    let nobody = staff_with_role(lms, &host, &owner, "librarian@rc1.edu.pk", "librarian").await;
    let (status, _, _) = get_pdf(
        lms,
        &host,
        &format!("/v1/students/{student_user_id}/report-card/{fall_term_id}"),
        &nobody,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = get_pdf(
        lms,
        &host,
        &format!("/v1/students/{student_user_id}/transcript"),
        &nobody,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A registrar-style account with user.view can -- the seeded `registrar`
    // role already carries it, so there's no need to mint a custom one.
    let registrar = staff_with_role(lms, &host, &owner, "registrar@rc1.edu.pk", "registrar").await;
    let (status, _, bytes) = get_pdf(
        lms,
        &host,
        &format!("/v1/students/{student_user_id}/report-card/{fall_term_id}"),
        &registrar,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF"));
    let (status, _, bytes) = get_pdf(
        lms,
        &host,
        &format!("/v1/students/{student_user_id}/transcript"),
        &registrar,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF"));
}
