//! In-app notifications (`mlms_notify`): a section-scoped announcement
//! and `bins/workers`' assignment-reminder job both write one, `GET
//! /v1/me/notifications` reads them back, `POST …/read` is idempotent and
//! scoped to the caller, and the dashboard's `unread_notifications` count
//! reflects reality — against a real database, see `common::TestEnv`.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use workers::Worker;

use crate::common;
use common::{PASSWORD, TestEnv, call};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// A section with one active enrollment, an activated student login (unlike
/// `jobs.rs`'s fixture, this file's tests need the student signed in to call
/// `/v1/me/notifications`), and a published, undated assignment. Returns
/// `(section_id, assignment_id, student_token)`.
async fn section_with_student(
    env: &TestEnv,
    host: &str,
    owner: &str,
    slug: &str,
) -> (String, String, String) {
    let send = |method: Method, uri: &str, body: Option<Value>| {
        let (host, uri, owner) = (host.to_owned(), uri.to_owned(), owner.to_owned());
        async move { call(&env.lms, method, &host, &uri, Some(&owner), body).await }
    };

    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "credit_hours": 3.0})),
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
        Some(json!({"code": "A"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    let section_id = text(&section["id"]);

    let email = format!("zoya.khan@{slug}.example.com");
    let (status, admitted) = send(
        Method::POST,
        "/v1/students",
        Some(json!({
            "first_name": "Zoya", "last_name": "Khan", "date_of_birth": "2005-01-01",
            "email": email
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let student_id = text(&admitted["student"]["user_id"]);
    let username = text(&admitted["student"]["username"]);
    let temp_password = text(&admitted["temporary_password"]);

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        Some(json!({"student_user_id": student_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        Some(json!({"title": "Essay 1", "max_points": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = text(&assignment["id"]);

    // Activate the student's own login (change the temporary password),
    // matching `announcements.rs`'s own fixture.
    let (status, session) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": temp_password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = text(&session["access_token"]);
    let (status, changed) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": temp_password, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{changed}");
    let (status, session) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let student_token = text(&session["access_token"]);

    (section_id, assignment_id, student_token)
}

#[tokio::test]
async fn a_section_announcement_notifies_its_students_in_app_read_and_dashboard_agree() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("notif1", "owner@notif1.edu.pk").await;
    let (section_id, _assignment_id, student_token) =
        section_with_student(&env, &host, &owner, "notif1").await;

    // No notifications yet: an unrelated write (enrolling, creating the
    // assignment) shouldn't have produced one.
    let (status, before) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert_eq!(before, json!([]));
    let (status, dashboard_before) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/dashboard",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dashboard_before}");
    assert_eq!(dashboard_before["unread_notifications"], 0);

    let (status, posted) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/announcements",
        Some(&owner),
        Some(json!({
            "scope_type": "section", "scope_id": section_id,
            "title": "Quiz moved", "body": "The quiz moved to Friday"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{posted}");

    let (status, after) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    let rows = after.as_array().expect("array");
    assert_eq!(rows.len(), 1, "{after}");
    assert_eq!(rows[0]["title"], "Quiz moved");
    assert_eq!(rows[0]["body"], "The quiz moved to Friday");
    assert_eq!(rows[0]["read"], false);
    let notification_id = text(&rows[0]["id"]);

    let (status, dashboard_after) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/dashboard",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dashboard_after}");
    assert_eq!(dashboard_after["unread_notifications"], 1);

    // Someone else can't mark another user's notification read.
    let other = env
        .user_with_role(&host, "other@notif1.edu.pk", "Other", "librarian")
        .await;
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/me/notifications/{notification_id}/read"),
        Some(&other),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "a no-op, not an error");
    let (_, still_unread) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/dashboard",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(
        still_unread["unread_notifications"], 1,
        "someone else's read request didn't touch this student's notification"
    );

    // Marking it read is reflected on both the list and the dashboard count,
    // and marking it again is a harmless no-op.
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/me/notifications/{notification_id}/read"),
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/me/notifications/{notification_id}/read"),
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "marking read again is a no-op"
    );

    let (_, after_read) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(after_read[0]["read"], true, "{after_read}");
    let (_, dashboard_read) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/dashboard",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(dashboard_read["unread_notifications"], 0);
}

#[tokio::test]
async fn an_assignment_reminder_job_also_writes_an_in_app_notification() {
    let env = TestEnv::start_with(|settings| {
        settings.jobs.assignment_reminder_lead_secs = 0;
    })
    .await;
    let (host, owner) = env.organization("notif2", "owner@notif2.edu.pk").await;
    let (_section_id, assignment_id, student_token) =
        section_with_student(&env, &host, &owner, "notif2").await;
    let tenant_db = env.tenant_db(&host).await;

    sqlx::query("UPDATE assignments SET due_at = now() + interval '30 seconds' WHERE id = $1")
        .bind(uuid::Uuid::parse_str(&assignment_id).expect("uuid"))
        .execute(&tenant_db)
        .await
        .expect("set due_at");

    let worker = Worker::from_settings(&env.settings).expect("worker");
    let processed = worker.run_once().await.expect("run_once");
    assert!(processed, "the due assignment's reminder should be claimed");

    let (status, notifications) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{notifications}");
    let rows = notifications.as_array().expect("array");
    assert_eq!(rows.len(), 1, "{notifications}");
    assert!(
        rows[0]["title"]
            .as_str()
            .expect("string")
            .contains("Essay 1"),
        "{notifications}"
    );
    assert_eq!(rows[0]["read"], false);
}
