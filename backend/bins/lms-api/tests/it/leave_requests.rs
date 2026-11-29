//! Leave requests (PLAN.md §6): staff and students submit
//! their own, department-scoped reviewers (`leave.manage`) approve or
//! reject them, and neither the review nor the requester's own inbox leaks
//! across departments -- against a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn leave_requests_are_reviewed_within_their_own_department() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // Two departments so cross-department review is meaningfully checkable.
    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science"})),
    )
    .await;
    let cs_id = text(&cs["id"]);
    let (_, math) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "MATH", "name": "Mathematics"})),
    )
    .await;
    let math_id = text(&math["id"]);

    // Sara heads CS and will review its leave requests; Basit heads Math
    // and must never be able to touch CS's.
    let (status, sara) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Sara", "last_name": "Khan", "department_id": cs_id,
            "email": "sara.hod@example.com",
            "roles": [{"role": "head_of_department", "scope_type": "department", "scope_id": cs_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sara}");
    let (status, basit) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Basit", "last_name": "Sheikh", "department_id": math_id,
            "email": "basit.hod@example.com",
            "roles": [{"role": "head_of_department", "scope_type": "department", "scope_id": math_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{basit}");

    // A CS teacher and a CS student, each requesting their own leave.
    let (status, ali) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Ali", "last_name": "Raza", "department_id": cs_id,
            "email": "ali.teacher@example.com",
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": cs_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ali}");
    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({
            "first_name": "Zara", "last_name": "Iqbal", "department_id": cs_id,
            "email": "zara.student@example.com"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");

    // Every admitted account starts on a temporary password; sign in with
    // it once and set the shared test password, same as every other e2e
    // test that needs a working session afterward.
    let set_password = |login: &str, temp: &str| {
        let (host, login, temp) = (host.clone(), login.to_owned(), temp.to_owned());
        async move {
            let (status, session) = call(
                lms,
                Method::POST,
                &host,
                "/v1/auth/login",
                None,
                Some(json!({"login": login, "password": temp})),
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
                Some(json!({"current_password": temp, "new_password": common::PASSWORD})),
            )
            .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
    };
    set_password("sara.hod@example.com", &text(&sara["temporary_password"])).await;
    set_password("basit.hod@example.com", &text(&basit["temporary_password"])).await;
    set_password("ali.teacher@example.com", &text(&ali["temporary_password"])).await;
    set_password(
        "zara.student@example.com",
        &text(&zara["temporary_password"]),
    )
    .await;

    let sara_token = env.login(&host, "sara.hod@example.com").await;
    let basit_token = env.login(&host, "basit.hod@example.com").await;
    let ali_token = env.login(&host, "ali.teacher@example.com").await;
    let zara_token = env.login(&host, "zara.student@example.com").await;

    // Validation, before anything real is submitted.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/leave-requests",
        Some(&ali_token),
        Some(json!({"starts_on": "not-a-date", "ends_on": "2026-10-07", "reason": "Sick"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/leave-requests",
        Some(&ali_token),
        Some(json!({"starts_on": "2026-10-07", "ends_on": "2026-10-05", "reason": "Sick"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "end before start");
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/leave-requests",
        Some(&ali_token),
        Some(json!({"starts_on": "2026-10-05", "ends_on": "2026-10-07", "reason": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "blank reason");

    // Ali (staff) and Zara (student) each submit a real request.
    let (status, ali_request) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/leave-requests",
        Some(&ali_token),
        Some(json!({
            "starts_on": "2026-10-05", "ends_on": "2026-10-07", "reason": "Family emergency"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ali_request}");
    assert_eq!(ali_request["state"], "pending");
    assert_eq!(ali_request["department_id"], cs_id.as_str());
    let ali_request_id = text(&ali_request["id"]);

    let (status, zara_request) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/leave-requests",
        Some(&zara_token),
        Some(json!({
            "starts_on": "2026-11-01", "ends_on": "2026-11-02", "reason": "Medical appointment"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara_request}");
    let zara_request_id = text(&zara_request["id"]);

    // Each requester's own inbox shows only their own request.
    let (_, ali_own) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/leave-requests",
        Some(&ali_token),
        None,
    )
    .await;
    let ali_own = ali_own.as_array().expect("array");
    assert_eq!(ali_own.len(), 1);
    assert_eq!(ali_own[0]["id"], ali_request_id.as_str());

    // Basit (Math HOD) sees neither CS request and can't approve one either.
    let (_, basit_inbox) = call(
        lms,
        Method::GET,
        &host,
        "/v1/leave-requests",
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(basit_inbox.as_array().expect("array").len(), 0);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/leave-requests/{ali_request_id}/approve"),
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Sara (CS HOD) sees both, in her own department's inbox.
    let (_, sara_inbox) = call(
        lms,
        Method::GET,
        &host,
        "/v1/leave-requests?state=pending",
        Some(&sara_token),
        None,
    )
    .await;
    let sara_inbox = sara_inbox.as_array().expect("array");
    assert_eq!(sara_inbox.len(), 2, "{sara_inbox:?}");

    // She approves Ali's...
    let (status, approved) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/leave-requests/{ali_request_id}/approve"),
        Some(&sara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["state"], "approved");

    // ...and it can't be reviewed twice.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/leave-requests/{ali_request_id}/approve"),
        Some(&sara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // ...and rejects Zara's, with a note. Rejecting needs a note.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/leave-requests/{zara_request_id}/reject"),
        Some(&sara_token),
        Some(json!({"note": ""})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, rejected) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/leave-requests/{zara_request_id}/reject"),
        Some(&sara_token),
        Some(json!({"note": "Overlaps with the mid-term"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["state"], "rejected");
    assert_eq!(rejected["review_note"], "Overlaps with the mid-term");

    // Both requesters were emailed and in-app notified of their own decision.
    let ali_email = env
        .outbox
        .last_to("ali.teacher@example.com")
        .expect("email");
    assert!(ali_email.text.contains("approved"), "{}", ali_email.text);
    let zara_email = env
        .outbox
        .last_to("zara.student@example.com")
        .expect("email");
    assert!(zara_email.text.contains("rejected"), "{}", zara_email.text);
    assert!(
        zara_email.text.contains("Overlaps with the mid-term"),
        "{}",
        zara_email.text
    );

    let (_, ali_notifications) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&ali_token),
        None,
    )
    .await;
    let ali_notifications = ali_notifications.as_array().expect("array");
    assert!(
        ali_notifications
            .iter()
            .any(|n| n["title"].as_str().expect("string").contains("approved")),
        "{ali_notifications:?}"
    );

    // Sara's inbox is now empty of pending requests.
    let (_, sara_pending_after) = call(
        lms,
        Method::GET,
        &host,
        "/v1/leave-requests?state=pending",
        Some(&sara_token),
        None,
    )
    .await;
    assert_eq!(sara_pending_after.as_array().expect("array").len(), 0);
}
