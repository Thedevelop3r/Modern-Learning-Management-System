//! Message moderation & reporting (PLAN.md §6, the
//! other half of "Direct & group chat"): a conversation participant
//! reports a message, only someone holding `chat.moderate` can see or
//! resolve reports, and resolving one is atomic -- against a real
//! database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn a_reported_message_is_reviewed_only_by_a_moderator_and_resolved_once() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps", "owner@gps.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    let (status, ali) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Ali", "last_name": "Raza",
            "email": "ali.teacher@example.com",
            "roles": [{"role": "teacher"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ali}");
    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({
            "first_name": "Zara", "last_name": "Iqbal",
            "email": "zara.student@example.com"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_user_id = text(&zara["student"]["user_id"]);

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
    set_password("ali.teacher@example.com", &text(&ali["temporary_password"])).await;
    set_password(
        "zara.student@example.com",
        &text(&zara["temporary_password"]),
    )
    .await;
    let ali_token = env.login(&host, "ali.teacher@example.com").await;
    let zara_token = env.login(&host, "zara.student@example.com").await;

    let (status, conversation) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"recipient_user_id": zara_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{conversation}");
    let conversation_id = text(&conversation["id"]);

    let (status, message) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&ali_token),
        Some(json!({"body": "unkind words"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{message}");
    let message_id = text(&message["id"]);

    // Validation before a real report.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/messages/{message_id}/report"),
        Some(&zara_token),
        Some(json!({"reason": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "blank reason");
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/messages/00000000-0000-0000-0000-000000000000/report",
        Some(&zara_token),
        Some(json!({"reason": "Rude"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "unknown message");

    // A third, uninvolved teacher can't report a message from a
    // conversation they aren't part of.
    let (status, basit) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Basit", "last_name": "Sheikh",
            "email": "basit.teacher@example.com",
            "roles": [{"role": "teacher"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{basit}");
    set_password(
        "basit.teacher@example.com",
        &text(&basit["temporary_password"]),
    )
    .await;
    let basit_token = env.login(&host, "basit.teacher@example.com").await;
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/messages/{message_id}/report"),
        Some(&basit_token),
        Some(json!({"reason": "Nosy"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Zara reports the real message.
    let (status, report) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/messages/{message_id}/report"),
        Some(&zara_token),
        Some(json!({"reason": "This felt unkind"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report}");
    let report_id = text(&report["id"]);
    assert_eq!(text(&report["message_body"]), "unkind words");
    assert_eq!(text(&report["sender_display_name"]), "Ali Raza");
    assert_eq!(text(&report["reporter_display_name"]), "Zara Iqbal");
    assert_eq!(text(&report["status"]), "open");

    // Ali (a teacher, no chat.moderate) can't see or resolve reports.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/message-reports",
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/message-reports/{report_id}/resolve"),
        Some(&ali_token),
        Some(json!({"action": "dismiss"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The owner (holds every permission) sees the open report.
    let (status, open_reports) = call(
        lms,
        Method::GET,
        &host,
        "/v1/message-reports?status=open",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let open_reports = open_reports.as_array().expect("array");
    assert_eq!(open_reports.len(), 1);
    assert_eq!(text(&open_reports[0]["id"]), report_id);

    // Bad action is rejected before anything is resolved.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/message-reports/{report_id}/resolve"),
        Some(&owner),
        Some(json!({"action": "ignore"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // A nonexistent report 404s.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/message-reports/00000000-0000-0000-0000-000000000000/resolve",
        Some(&owner),
        Some(json!({"action": "dismiss"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Dismissing leaves the message itself untouched.
    let (status, resolved) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/message-reports/{report_id}/resolve"),
        Some(&owner),
        Some(json!({"action": "dismiss"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resolved}");
    assert_eq!(text(&resolved["status"]), "resolved");
    assert_eq!(text(&resolved["action_taken"]), "dismissed");
    let (status, messages) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(messages.as_array().expect("array").len(), 1, "still there");

    // Resolving the same report twice 409s.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/message-reports/{report_id}/resolve"),
        Some(&owner),
        Some(json!({"action": "dismiss"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // A second message, reported and this time deleted outright.
    let (status, message2) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&ali_token),
        Some(json!({"body": "worse words"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let message2_id = text(&message2["id"]);
    let (status, report2) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/messages/{message2_id}/report"),
        Some(&zara_token),
        Some(json!({"reason": "Worse"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let report2_id = text(&report2["id"]);
    let (status, resolved2) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/message-reports/{report2_id}/resolve"),
        Some(&owner),
        Some(json!({"action": "delete_message"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resolved2}");
    assert_eq!(text(&resolved2["action_taken"]), "message_deleted");
    assert!(resolved2["message_id"].is_null());
    let (status, messages_after) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let messages_after = messages_after.as_array().expect("array");
    assert_eq!(messages_after.len(), 1, "the deleted message is gone");
    assert_eq!(text(&messages_after[0]["body"]), "unkind words");
}
