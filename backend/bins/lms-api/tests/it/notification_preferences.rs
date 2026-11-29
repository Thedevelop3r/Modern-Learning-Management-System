//! Notification preferences (PLAN.md §6): a per-kind
//! opt-out for the email and push channels, enforced by `mlms_notify`
//! itself and by every module that sends its own email alongside it. The
//! in-app channel is never gated -- against a real database, see
//! `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn opting_out_of_email_leaves_the_in_app_record_untouched() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // A department, course, term, offering and one section a student can
    // be enrolled in and emailed a section-scoped announcement through.
    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science"})),
    )
    .await;
    let department_id = text(&cs["id"]);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "department_id": department_id})),
    )
    .await;
    let course_id = text(&course["id"]);
    let (_, year) = send(
        Method::POST,
        "/v1/academic-years",
        &owner,
        Some(json!({
            "name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    let year_id = text(&year["id"]);
    let (_, term) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        &owner,
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term_id = text(&term["id"]);
    let (_, offering) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": course_id, "term_id": term_id})),
    )
    .await;
    let offering_id = text(&offering["id"]);
    let (status, section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        &owner,
        Some(json!({"code": "A"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    let section_id = text(&section["id"]);

    let (status, alice) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({
            "first_name": "Alice", "last_name": "Khan",
            "email": "alice@example.com"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{alice}");
    let alice_temp = text(&alice["temporary_password"]);

    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "alice.khan", "password": alice_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": alice_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let alice_token = env.login(&host, "alice.khan").await;

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": text(&alice["student"]["user_id"])})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Defaults: every known kind starts with both channels on.
    let (status, defaults) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/notification-preferences",
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let defaults = defaults.as_array().expect("array");
    assert_eq!(defaults.len(), 7, "{defaults:?}");
    let announcement_default = defaults
        .iter()
        .find(|p| p["kind"] == "announcement")
        .expect("announcement kind present");
    assert_eq!(announcement_default["email"], true);
    assert_eq!(announcement_default["push"], true);

    // An unknown kind is rejected.
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/me/notification-preferences/not-a-real-kind",
        Some(&alice_token),
        Some(json!({"email": false, "push": false})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Alice turns off email for announcements, keeping push on.
    let (status, updated) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/me/notification-preferences/announcement",
        Some(&alice_token),
        Some(json!({"email": false, "push": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["email"], false);
    assert_eq!(updated["push"], true);

    let (_, after) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/notification-preferences",
        Some(&alice_token),
        None,
    )
    .await;
    let after = after.as_array().expect("array");
    let announcement_after = after
        .iter()
        .find(|p| p["kind"] == "announcement")
        .expect("announcement kind present");
    assert_eq!(announcement_after["email"], false);
    // Every other kind is untouched by that one update.
    let leave_after = after
        .iter()
        .find(|p| p["kind"] == "leave_decision")
        .expect("leave_decision kind present");
    assert_eq!(leave_after["email"], true);
    assert_eq!(leave_after["push"], true);

    // A section-scoped announcement now reaches Alice in-app, but never by
    // email -- the opt-out actually suppresses the channel it names.
    let (status, announcement) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({
            "scope_type": "section", "scope_id": section_id,
            "title": "Quiz moved", "body": "The quiz moved to Friday"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{announcement}");

    assert!(
        env.outbox.last_to("alice@example.com").is_none(),
        "alice opted out of announcement email"
    );
    let (_, alice_notifications) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&alice_token),
        None,
    )
    .await;
    let alice_notifications = alice_notifications.as_array().expect("array");
    assert!(
        alice_notifications
            .iter()
            .any(|n| n["title"].as_str().expect("string").contains("Quiz moved")),
        "the in-app record still exists regardless of the email opt-out: {alice_notifications:?}"
    );

    // Turning email back on restores it for the next announcement.
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/me/notification-preferences/announcement",
        Some(&alice_token),
        Some(json!({"email": true, "push": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, second) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({
            "scope_type": "section", "scope_id": section_id,
            "title": "Room changed", "body": "Now in Room 12"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let restored_email = env
        .outbox
        .last_to("alice@example.com")
        .expect("email restored after re-enabling the announcement preference");
    assert!(restored_email.subject.contains("Room changed"));
}
