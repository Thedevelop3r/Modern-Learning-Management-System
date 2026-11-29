//! Enrolment, manual timetable, manual attendance and course content
//! (uploads/downloads against real MinIO) — against real Postgres, MinIO and
//! NATS. Requires Docker.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use uuid::Uuid;

/// Structure, a term, an offering and one section a test can enrol into.
/// Returns `(campus_id, department_id, term_id, section_id)`.
async fn make_section(
    lms: &axum::Router,
    host: &str,
    owner: &str,
) -> (String, String, String, String) {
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
    let section_id = text(&section["id"]);
    (campus_id, cs_id, term_id, section_id)
}

/// Admits an adult student and returns their user id and login (username).
async fn admit(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    first: &str,
    campus_id: &str,
    department_id: &str,
) -> (String, String, String) {
    let (status, admitted) = call(
        lms,
        Method::POST,
        host,
        "/v1/students",
        Some(owner),
        Some(json!({
            "first_name": first, "last_name": "Test", "date_of_birth": "2000-01-01",
            "campus_id": campus_id, "department_id": department_id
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
    let password = admitted["temporary_password"]
        .as_str()
        .expect("password")
        .to_owned();
    (user_id, username, password)
}

/// Logs a freshly-admitted account in, replaces its temporary password (a
/// student must do this before `Access`-gated self-service endpoints let
/// them through) and returns a token good for those endpoints.
async fn activate(
    lms: &axum::Router,
    host: &str,
    username: &str,
    temporary_password: &str,
) -> String {
    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": temporary_password})),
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
        Some(json!({"current_password": temporary_password, "new_password": PASSWORD})),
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
    session["access_token"].as_str().expect("token").to_owned()
}

#[tokio::test]
async fn students_are_enrolled_and_tracked() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps", "owner@gps.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (campus_id, dept_id, term_id, section_id) = make_section(lms, &host, &owner).await;
    let (_, course2) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS102", "title": "Data Structures", "department_id": dept_id})),
    )
    .await;
    let course2_id = text(&course2["id"]);
    let (_, offering2) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": course2_id, "term_id": term_id})),
    )
    .await;
    let offering2_id = text(&offering2["id"]);
    let (status, full_section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering2_id}/sections"),
        &owner,
        Some(json!({"code": "A", "campus_id": campus_id, "capacity": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{full_section}");
    let full_section_id = text(&full_section["id"]);

    let (alice_id, alice_user, alice_pass) =
        admit(lms, &host, &owner, "Alice", &campus_id, &dept_id).await;
    let (bob_id, _, _) = admit(lms, &host, &owner, "Bob", &campus_id, &dept_id).await;
    let (carol_id, _, _) = admit(lms, &host, &owner, "Carol", &campus_id, &dept_id).await;

    // Enrolment: roster, duplicate refused, drop keeps history, re-enrol works.
    let enroll_uri = format!("/v1/sections/{section_id}/enrollments");
    let (status, _) = send(
        Method::POST,
        &enroll_uri,
        &owner,
        Some(json!({"student_user_id": alice_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, dup) = send(
        Method::POST,
        &enroll_uri,
        &owner,
        Some(json!({"student_user_id": alice_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup}");
    let (status, _) = send(
        Method::POST,
        &enroll_uri,
        &owner,
        Some(json!({"student_user_id": bob_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, unknown) = send(
        Method::POST,
        &enroll_uri,
        &owner,
        Some(json!({"student_user_id": "00000000-0000-7000-8000-000000000000"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{unknown}");

    let (status, roster) = send(Method::GET, &enroll_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(roster.as_array().expect("array").len(), 2);

    let (status, _) = send(
        Method::DELETE,
        &format!("{enroll_uri}/{bob_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, active) = send(Method::GET, &enroll_uri, &owner, None).await;
    assert_eq!(active.as_array().expect("array").len(), 1);
    let (_, all) = send(
        Method::GET,
        &format!("{enroll_uri}?status=all"),
        &owner,
        None,
    )
    .await;
    assert_eq!(all.as_array().expect("array").len(), 2);
    let (status, redrop) = send(
        Method::DELETE,
        &format!("{enroll_uri}/{bob_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{redrop}");
    let (status, _) = send(
        Method::POST,
        &enroll_uri,
        &owner,
        Some(json!({"student_user_id": bob_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "re-enrolling after a drop");
    let (_, active) = send(Method::GET, &enroll_uri, &owner, None).await;
    assert_eq!(active.as_array().expect("array").len(), 2);

    // Capacity.
    let full_uri = format!("/v1/sections/{full_section_id}/enrollments");
    let (status, _) = send(
        Method::POST,
        &full_uri,
        &owner,
        Some(json!({"student_user_id": alice_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, full) = send(
        Method::POST,
        &full_uri,
        &owner,
        Some(json!({"student_user_id": carol_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{full}");

    // Self and staff views.
    let (status, mine) = send(
        Method::GET,
        &format!("/v1/students/{alice_id}/enrollments"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine.as_array().expect("array").len(), 2, "{mine}");

    let alice_token = activate(lms, &host, &alice_user, &alice_pass).await;
    let (status, own) = send(Method::GET, "/v1/me/enrollments", &alice_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(own.as_array().expect("array").len(), 2);

    // No relevant permission.
    let librarian = env
        .user_with_role(&host, "lib@gps.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::POST,
        &enroll_uri,
        &librarian,
        Some(json!({"student_user_id": carol_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Timetable.
    let timetable_uri = format!("/v1/sections/{section_id}/timetable");
    let (status, bad_day) = send(
        Method::POST,
        &timetable_uri,
        &owner,
        Some(json!({"day_of_week": 9, "starts_at": "08:00", "ends_at": "08:45"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_day}");
    let (status, backwards) = send(
        Method::POST,
        &timetable_uri,
        &owner,
        Some(json!({"day_of_week": 1, "starts_at": "09:00", "ends_at": "08:00"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{backwards}");
    let (status, period) = send(
        Method::POST,
        &timetable_uri,
        &owner,
        Some(json!({"day_of_week": 1, "starts_at": "08:00", "ends_at": "08:45", "location": "Room 101"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{period}");
    let period_id = text(&period["id"]);
    let (status, periods) = send(Method::GET, &timetable_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(periods.as_array().expect("array").len(), 1);
    let (status, updated) = send(
        Method::PATCH,
        &format!("/v1/timetable/{period_id}"),
        &owner,
        Some(json!({"day_of_week": 2, "starts_at": "09:00", "ends_at": "09:45", "location": "Room 202"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["day_of_week"], 2);

    let (status, my_timetable) = send(Method::GET, "/v1/me/timetable", &alice_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let my_timetable = my_timetable.as_array().expect("array");
    assert_eq!(my_timetable.len(), 1);
    assert_eq!(my_timetable[0]["section_code"], "A");
    assert_eq!(my_timetable[0]["course_code"], "CS101");

    let (status, refused) = send(
        Method::POST,
        &timetable_uri,
        &librarian,
        Some(json!({"day_of_week": 3, "starts_at": "08:00", "ends_at": "08:45"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/timetable/{period_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, empty) = send(Method::GET, &timetable_uri, &owner, None).await;
    assert_eq!(empty.as_array().expect("array").len(), 0);

    // Attendance.
    let attendance_uri = format!("/v1/sections/{section_id}/attendance");
    let (status, invalid_status) = send(
        Method::PUT,
        &attendance_uri,
        &owner,
        Some(json!({
            "session_date": "2026-09-16",
            "records": [{"student_user_id": alice_id, "status": "sick"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{invalid_status}");
    let (status, dup_student) = send(
        Method::PUT,
        &attendance_uri,
        &owner,
        Some(json!({
            "session_date": "2026-09-16",
            "records": [
                {"student_user_id": alice_id, "status": "present"},
                {"student_user_id": alice_id, "status": "absent"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{dup_student}");
    let (status, not_enrolled) = send(
        Method::PUT,
        &attendance_uri,
        &owner,
        Some(json!({
            "session_date": "2026-09-16",
            "records": [{"student_user_id": carol_id, "status": "present"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{not_enrolled}",);

    let (status, marked) = send(
        Method::PUT,
        &attendance_uri,
        &owner,
        Some(json!({
            "session_date": "2026-09-16",
            "records": [
                {"student_user_id": alice_id, "status": "present"},
                {"student_user_id": bob_id, "status": "absent", "note": "No call, no show"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    assert_eq!(marked.as_array().expect("array").len(), 2);

    let (status, remarked) = send(
        Method::PUT,
        &attendance_uri,
        &owner,
        Some(json!({
            "session_date": "2026-09-16",
            "records": [{"student_user_id": alice_id, "status": "late"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let remarked = remarked.as_array().expect("array");
    let alice_row = remarked
        .iter()
        .find(|r| r["student_user_id"] == alice_id)
        .expect("alice");
    assert_eq!(alice_row["status"], "late");

    let (status, list) = send(
        Method::GET,
        &format!("{attendance_uri}?date=2026-09-16"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().expect("array").len(), 2);

    let (status, staff_view) = send(
        Method::GET,
        &format!("/v1/students/{alice_id}/attendance"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(staff_view.as_array().expect("array").len(), 1);

    let (status, own_attendance) = send(Method::GET, "/v1/me/attendance", &alice_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(own_attendance.as_array().expect("array").len(), 1);

    let (status, refused) = send(
        Method::PUT,
        &attendance_uri,
        &librarian,
        Some(json!({
            "session_date": "2026-09-17",
            "records": [{"student_user_id": alice_id, "status": "present"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused_view) = send(
        Method::GET,
        &format!("{attendance_uri}?date=2026-09-16"),
        &librarian,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused_view}");
}

#[tokio::test]
async fn enrollment_add_and_drop_requests_are_reviewed() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("erq", "owner@erq.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (campus_id, dept_id, _term_id, section_id) = make_section(lms, &host, &owner).await;
    let (_alice_id, alice_user, alice_pass) =
        admit(lms, &host, &owner, "Alice", &campus_id, &dept_id).await;
    let (_bob_id, bob_user, bob_pass) =
        admit(lms, &host, &owner, "Bob", &campus_id, &dept_id).await;
    let (_carol_id, carol_user, carol_pass) =
        admit(lms, &host, &owner, "Carol", &campus_id, &dept_id).await;
    let alice_token = activate(lms, &host, &alice_user, &alice_pass).await;
    let bob_token = activate(lms, &host, &bob_user, &bob_pass).await;
    let carol_token = activate(lms, &host, &carol_user, &carol_pass).await;

    // Validation.
    for (body, why) in [
        (
            json!({"kind": "transfer", "section_id": section_id, "reason": "x"}),
            "invalid kind",
        ),
        (
            json!({"kind": "add", "section_id": section_id, "reason": ""}),
            "blank reason",
        ),
    ] {
        let (status, response) = send(
            Method::POST,
            "/v1/me/enrollment-requests",
            &alice_token,
            Some(body),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{why}: {response}"
        );
    }

    // The organisation's owner has no student record.
    let (status, no_student) = send(
        Method::POST,
        "/v1/me/enrollment-requests",
        &owner,
        Some(json!({"kind": "add", "section_id": section_id, "reason": "n/a"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{no_student}");

    // Alice requests to add the section; a second pending request for the
    // same section is refused.
    let (status, alice_add) = send(
        Method::POST,
        "/v1/me/enrollment-requests",
        &alice_token,
        Some(json!({"kind": "add", "section_id": section_id, "reason": "Switching electives"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{alice_add}");
    let alice_request_id = text(&alice_add["id"]);
    assert_eq!(alice_add["state"], "pending");
    let (status, dup) = send(
        Method::POST,
        "/v1/me/enrollment-requests",
        &alice_token,
        Some(json!({"kind": "add", "section_id": section_id, "reason": "Again"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup}");

    // A role with no enrollment.manage sees nothing to review (the list is
    // filtered per row, not gated wholesale).
    let librarian = env
        .user_with_role(&host, "lib@erq.edu.pk", "Lib", "librarian")
        .await;
    let (status, hidden) = send(Method::GET, "/v1/enrollment-requests", &librarian, None).await;
    assert_eq!(status, StatusCode::OK, "{hidden}");
    assert_eq!(hidden.as_array().expect("array").len(), 0);
    let (status, forbidden_approve) = send(
        Method::POST,
        &format!("/v1/enrollment-requests/{alice_request_id}/approve"),
        &librarian,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden_approve}");

    // The owner sees it and approves it, which performs the add for real.
    let (status, reviewable) = send(Method::GET, "/v1/enrollment-requests", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{reviewable}");
    assert_eq!(reviewable.as_array().expect("array").len(), 1);
    let (status, approved) = send(
        Method::POST,
        &format!("/v1/enrollment-requests/{alice_request_id}/approve"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["state"], "approved");
    let (status, alice_enrollments) =
        send(Method::GET, "/v1/me/enrollments", &alice_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(alice_enrollments.as_array().expect("array").len(), 1);

    // Reviewing an already-reviewed request is refused.
    let (status, already) = send(
        Method::POST,
        &format!("/v1/enrollment-requests/{alice_request_id}/approve"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{already}");

    // Bob requests to drop a section he was never enrolled in; approving it
    // fails (nothing to drop) and leaves the request pending rather than
    // silently marking it approved.
    let (status, bob_drop) = send(
        Method::POST,
        "/v1/me/enrollment-requests",
        &bob_token,
        Some(json!({"kind": "drop", "section_id": section_id, "reason": "Never joined"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bob_drop}");
    let bob_request_id = text(&bob_drop["id"]);
    let (status, failed_approve) = send(
        Method::POST,
        &format!("/v1/enrollment-requests/{bob_request_id}/approve"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{failed_approve}");
    let (status, still_pending) = send(
        Method::GET,
        &format!("/v1/enrollment-requests?section_id={section_id}&state=pending"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{still_pending}");
    assert_eq!(still_pending.as_array().expect("array").len(), 1);

    // Carol requests to add the section; the owner rejects it with a note.
    let (status, carol_add) = send(
        Method::POST,
        "/v1/me/enrollment-requests",
        &carol_token,
        Some(json!({"kind": "add", "section_id": section_id, "reason": "Interested"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{carol_add}");
    let carol_request_id = text(&carol_add["id"]);
    let (status, blank_note) = send(
        Method::POST,
        &format!("/v1/enrollment-requests/{carol_request_id}/reject"),
        &owner,
        Some(json!({"note": ""})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{blank_note}");
    let (status, rejected) = send(
        Method::POST,
        &format!("/v1/enrollment-requests/{carol_request_id}/reject"),
        &owner,
        Some(json!({"note": "Section is reserved for another cohort"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["state"], "rejected");
    assert_eq!(
        rejected["review_note"],
        "Section is reserved for another cohort"
    );

    let (status, carol_mine) = send(
        Method::GET,
        "/v1/me/enrollment-requests",
        &carol_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{carol_mine}");
    let mine = carol_mine.as_array().expect("array");
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["state"], "rejected");
}

#[tokio::test]
async fn course_prerequisites_gate_enrollment() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("prq", "owner@prq.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    // course1 (CS101) is the prerequisite of course2 (CS102).
    let (campus_id, dept_id, term_id, section1_id) = make_section(lms, &host, &owner).await;
    let (status, course1) = send(Method::GET, "/v1/courses", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{course1}");
    let course1_id = text(&course1.as_array().expect("array")[0]["id"]);

    let (status, course2) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS102", "title": "Data Structures", "department_id": dept_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{course2}");
    let course2_id = text(&course2["id"]);
    let (_, offering2) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": course2_id, "term_id": term_id})),
    )
    .await;
    let offering2_id = text(&offering2["id"]);
    let (status, section2) = send(
        Method::POST,
        &format!("/v1/offerings/{offering2_id}/sections"),
        &owner,
        Some(json!({"code": "A", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section2}");
    let section2_id = text(&section2["id"]);

    // Self-reference and a dangling prerequisite are both rejected.
    let (status, self_ref) = send(
        Method::PATCH,
        &format!("/v1/courses/{course2_id}"),
        &owner,
        Some(json!({
            "code": "CS102", "title": "Data Structures", "department_id": dept_id,
            "prerequisite_course_id": course2_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{self_ref}");
    let (status, dangling) = send(
        Method::PATCH,
        &format!("/v1/courses/{course2_id}"),
        &owner,
        Some(json!({
            "code": "CS102", "title": "Data Structures", "department_id": dept_id,
            "prerequisite_course_id": Uuid::now_v7()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{dangling}");

    // A real prerequisite is set and shown back.
    let (status, updated) = send(
        Method::PATCH,
        &format!("/v1/courses/{course2_id}"),
        &owner,
        Some(json!({
            "code": "CS102", "title": "Data Structures", "department_id": dept_id,
            "prerequisite_course_id": course1_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["prerequisite_course_id"], course1_id);
    assert_eq!(updated["prerequisite_course_code"], "CS101");

    // Updating the other end to point back would create a prerequisite cycle.
    let (status, cycle) = send(
        Method::PATCH,
        &format!("/v1/courses/{course1_id}"),
        &owner,
        Some(json!({
            "code": "CS101", "title": "Introduction to Computing",
            "department_id": dept_id, "prerequisite_course_id": course2_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{cycle}");

    let (student_id, _, _) = admit(lms, &host, &owner, "Dana", &campus_id, &dept_id).await;

    // Enrolling in course2 before completing course1 is refused.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/sections/{section2_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": student_id})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    let (status, csv_student) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({
            "first_name": "Casey", "last_name": "CSV", "date_of_birth": "2000-01-01",
            "campus_id": campus_id, "department_id": dept_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{csv_student}");
    let csv_student_code = csv_student["student"]["student_id"]
        .as_str()
        .expect("student_id");
    let request = Request::post(format!(
        "/v1/sections/{section2_id}/enrollments/import?dry_run=false"
    ))
    .header(header::HOST, &host)
    .header(header::AUTHORIZATION, format!("Bearer {owner}"))
    .header(header::CONTENT_TYPE, "text/csv")
    .body(Body::from(format!("student_id\n{csv_student_code}\n")))
    .expect("request");
    let (status, imported) = common::send(lms, request).await;
    assert_eq!(status, StatusCode::OK, "{imported}");
    assert_eq!(imported["committed"], false);
    assert!(
        imported["rows"][0]["errors"][0]
            .as_str()
            .expect("row error")
            .contains("prerequisite"),
        "{imported}"
    );

    // Enrolling in course1 (the prerequisite itself, which has none of its
    // own) works, but course2 is still refused while it's only active.
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section1_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": student_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, still_refused) = send(
        Method::POST,
        &format!("/v1/sections/{section2_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": student_id})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{still_refused}");

    // A role with no enrollment.manage can't mark it completed.
    let librarian = env
        .user_with_role(&host, "lib@prq.edu.pk", "Lib", "librarian")
        .await;
    let complete_uri = format!("/v1/sections/{section1_id}/enrollments/{student_id}/complete");
    let (status, forbidden) = send(Method::POST, &complete_uri, &librarian, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    // Completing course1 unlocks course2.
    let (status, _) = send(Method::POST, &complete_uri, &owner, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, no_longer_active) = send(Method::POST, &complete_uri, &owner, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{no_longer_active}");
    let (status, allowed) = send(
        Method::POST,
        &format!("/v1/sections/{section2_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": student_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{allowed}");
}

#[tokio::test]
async fn course_content_is_managed_and_served() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps2", "owner@gps2.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (campus_id, dept_id, _term_id, section_id) = make_section(lms, &host, &owner).await;
    let (dave_id, dave_user, dave_pass) =
        admit(lms, &host, &owner, "Dave", &campus_id, &dept_id).await;
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": dave_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let dave_token = activate(lms, &host, &dave_user, &dave_pass).await;

    // A student who isn't enrolled in the section can't see its content.
    let (_erin_id, erin_user, erin_pass) =
        admit(lms, &host, &owner, "Erin", &campus_id, &dept_id).await;
    let erin_token = activate(lms, &host, &erin_user, &erin_pass).await;

    let content_uri = format!("/v1/sections/{section_id}/content");
    let (status, refused) = send(Method::GET, &content_uri, &erin_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, empty) = send(Method::GET, &content_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty.as_array().expect("array").len(), 0);

    let (status, forbidden) = send(Method::GET, &content_uri, &dave_token, None).await;
    // Dave is enrolled, so he can view (an empty list either way, but must not be 403).
    assert_eq!(status, StatusCode::OK, "{forbidden}");

    let (status, module) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/modules"),
        &owner,
        Some(json!({"title": "Week 1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{module}");
    let module_id = text(&module["id"]);

    let (status, text_lesson) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({"title": "Welcome", "kind": "text", "body": "Welcome to CS101!"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{text_lesson}");
    assert_eq!(text_lesson["body"], "Welcome to CS101!");
    assert_eq!(text_lesson["upload_url"], Value::Null);

    let (status, bad_link) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({"title": "Slides", "kind": "link", "body": "not-a-url"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_link}");
    let (status, link_lesson) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({"title": "Slides", "kind": "link", "body": "https://example.com/slides"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{link_lesson}");

    let (status, draft_lesson) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({"title": "Draft notes", "kind": "text", "body": "Not ready", "published": false})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft_lesson}");
    let draft_id = text(&draft_lesson["id"]);

    let (status, file_lesson) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({
            "title": "Syllabus",
            "kind": "file",
            "file_name": "syllabus.pdf",
            "content_type": "application/pdf",
            "file_size": 11
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{file_lesson}");
    let file_lesson_id = text(&file_lesson["id"]);
    let upload_url = file_lesson["upload_url"]
        .as_str()
        .expect("upload url")
        .to_owned();

    // Upload the bytes directly to MinIO via the presigned URL.
    let bytes = b"hello pdf!".to_vec();
    let put_url = upload_url.clone();
    let put_bytes = bytes.clone();
    let upload = tokio::task::spawn_blocking(move || {
        ureq::put(&put_url)
            .content_type("application/pdf")
            .send(put_bytes.as_slice())
    })
    .await
    .expect("join")
    .expect("upload succeeds");
    assert!(upload.status().is_success(), "{:?}", upload.status());

    // Manager sees every lesson (including the draft); the enrolled student
    // sees only published ones.
    let (status, as_owner) = send(Method::GET, &content_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    let modules = as_owner.as_array().expect("array");
    assert_eq!(modules.len(), 1);
    assert_eq!(modules[0]["lessons"].as_array().expect("array").len(), 4);

    let (status, as_student) = send(Method::GET, &content_uri, &dave_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let modules = as_student.as_array().expect("array");
    let lessons = modules[0]["lessons"].as_array().expect("array");
    assert_eq!(lessons.len(), 3, "the draft is hidden: {lessons:?}");
    assert!(!lessons.iter().any(|l| l["id"] == draft_id));

    // Download round-trip, as the enrolled student.
    let (status, download) = send(
        Method::GET,
        &format!("/v1/lessons/{file_lesson_id}/download"),
        &dave_token,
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

    // The draft lesson isn't downloadable by the student even by guessing
    // its id (it isn't a file lesson here, but a non-manager also can't
    // reach an unpublished file's download).
    let (status, refused) = send(
        Method::GET,
        &format!("/v1/lessons/{draft_id}/download"),
        &dave_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");

    // Deleting the lesson removes the object from the bucket.
    let bucket = mlms_storage::tenant_bucket_name(
        &env.settings.object_storage.bucket_prefix,
        env.state
            .registry
            .resolve_host(&host)
            .await
            .expect("resolve")
            .expect("tenant")
            .context
            .tenant_id,
    );
    let key = format!("sections/{section_id}/content/{file_lesson_id}/syllabus.pdf");
    assert!(
        env.state
            .storage
            .head_object()
            .bucket(&bucket)
            .key(&key)
            .send()
            .await
            .is_ok(),
        "object exists before delete"
    );
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/lessons/{file_lesson_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        env.state
            .storage
            .head_object()
            .bucket(&bucket)
            .key(&key)
            .send()
            .await
            .is_err(),
        "object removed after delete"
    );

    // No relevant permission.
    let librarian = env
        .user_with_role(&host, "lib@gps2.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/modules"),
        &librarian,
        Some(json!({"title": "Sneaky"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused_view) = send(Method::GET, &content_uri, &librarian, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused_view}");

    // Deleting the module cascades to its remaining lessons.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/modules/{module_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, after) = send(Method::GET, &content_uri, &owner, None).await;
    assert_eq!(after.as_array().expect("array").len(), 0);
}

/// Video transcoding to HLS: uploading a `video/` file lesson
/// gets a `pending` transcode status right away, enqueues a job, and --
/// since the test settings configure no `ffmpeg` -- running the worker marks it `failed` with a clear reason rather than leaving it
/// `pending` forever or crashing. A non-video file lesson never gets a
/// transcode status at all.
#[tokio::test]
async fn video_lessons_get_a_transcode_status_and_fail_cleanly_without_ffmpeg() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps3", "owner@gps3.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (campus_id, department_id, _term_id, section_id) = make_section(lms, &host, &owner).await;
    let (student_user_id, student_username, temporary_password) =
        admit(lms, &host, &owner, "Student", &campus_id, &department_id).await;
    let student_token = activate(lms, &host, &student_username, &temporary_password).await;
    let (status, enrolled) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({ "student_user_id": student_user_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{enrolled}");
    let (status, module) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/modules"),
        &owner,
        Some(json!({"title": "Week 1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{module}");
    let module_id = text(&module["id"]);

    // A plain PDF never gets a transcode status.
    let (status, pdf_lesson) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({
            "title": "Handout", "kind": "file", "file_name": "handout.pdf",
            "content_type": "application/pdf", "file_size": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{pdf_lesson}");
    let pdf_lesson_id = text(&pdf_lesson["id"]);
    let (status, not_a_video) = send(
        Method::GET,
        &format!("/v1/lessons/{pdf_lesson_id}/hls"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{not_a_video}");

    // A video upload gets a pending transcode status immediately.
    let (status, video_lesson) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({
            "title": "Lecture 1", "kind": "file", "file_name": "lecture.mp4",
            "content_type": "video/mp4", "file_size": 6, "published": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{video_lesson}");
    let video_lesson_id = text(&video_lesson["id"]);
    let upload_url = video_lesson["upload_url"]
        .as_str()
        .expect("upload url")
        .to_owned();

    let (status, before_upload) = send(
        Method::GET,
        &format!("/v1/lessons/{video_lesson_id}/hls"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{before_upload}");
    assert_eq!(before_upload["status"], "pending");
    assert_eq!(before_upload["manifest_url"], Value::Null);

    // Upload the bytes for real, then let the worker pick the job up. (Not
    // exercised here: running the worker *before* the upload lands, which
    // bails with an error the job's own retry/backoff handles -- doing that
    // in this same test would leave the job backed off for a second or two,
    // racing this test's own next `run_once` for no real benefit.)
    let bytes = b"fakemp4".to_vec();
    let put_url = upload_url.clone();
    let put_bytes = bytes.clone();
    let upload = tokio::task::spawn_blocking(move || {
        ureq::put(&put_url)
            .content_type("video/mp4")
            .send(put_bytes.as_slice())
    })
    .await
    .expect("join")
    .expect("upload succeeds");
    assert!(upload.status().is_success(), "{:?}", upload.status());

    let worker = workers::Worker::from_settings(&env.settings).expect("worker");
    worker.run_once().await.expect("run_once");
    let (status, failed) = send(
        Method::GET,
        &format!("/v1/lessons/{video_lesson_id}/hls"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{failed}");
    assert_eq!(failed["status"], "failed", "{failed}");
    assert!(
        failed["error"].as_str().expect("error").contains("ffmpeg"),
        "{failed}"
    );

    let (status, hidden) = send(
        Method::GET,
        &format!("/v1/lessons/{video_lesson_id}/hls"),
        &student_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{hidden}");
}
