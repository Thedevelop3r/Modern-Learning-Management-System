//! Direct chat (PLAN.md §6): two people can start a
//! conversation, send messages, see it back only once read, and no third
//! party ever sees a conversation they aren't a participant of -- against
//! a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn a_conversation_is_started_read_and_stays_private_to_its_participants() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("dps", "owner@dps.edu.pk").await;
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
    let ali_user_id = text(&ali["staff"]["user_id"]);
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
        "basit.teacher@example.com",
        &text(&basit["temporary_password"]),
    )
    .await;
    set_password(
        "zara.student@example.com",
        &text(&zara["temporary_password"]),
    )
    .await;

    let ali_token = env.login(&host, "ali.teacher@example.com").await;
    let basit_token = env.login(&host, "basit.teacher@example.com").await;
    let zara_token = env.login(&host, "zara.student@example.com").await;

    // Can't start a conversation with yourself, or with someone who
    // doesn't exist.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"recipient_user_id": ali_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "message yourself");
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"recipient_user_id": "00000000-0000-0000-0000-000000000000"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "unknown recipient");

    // Ali starts a conversation with Zara.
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
    assert_eq!(text(&conversation["display_name"]), "Zara Iqbal");
    assert!(conversation["last_message_body"].is_null());

    // Starting again with the same recipient reuses the same conversation.
    let (status, again) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"recipient_user_id": zara_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(text(&again["id"]), conversation_id);

    // Validation before a real message is sent.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&ali_token),
        Some(json!({"body": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "blank body");
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&ali_token),
        Some(json!({"body": "a".repeat(4001)})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "too long");

    // Basit is nobody here: no access to the conversation or its messages.
    let (status, basit_conversations) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/conversations",
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(basit_conversations.as_array().expect("array").is_empty());
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&basit_token),
        Some(json!({"body": "sneaky"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Ali sends a real message.
    let (status, message) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&ali_token),
        Some(json!({"body": "Hello Zara"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{message}");
    assert_eq!(text(&message["sender_display_name"]), "Ali Raza");
    assert_eq!(text(&message["body"]), "Hello Zara");

    // Zara sees it, unread, in her conversation list and in the thread.
    let (status, zara_conversations) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/conversations",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let zara_conversations = zara_conversations.as_array().expect("array");
    assert_eq!(zara_conversations.len(), 1);
    assert_eq!(
        text(&zara_conversations[0]["last_message_body"]),
        "Hello Zara"
    );
    assert_eq!(zara_conversations[0]["unread_count"], 1);

    let (status, zara_messages) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let zara_messages = zara_messages.as_array().expect("array");
    assert_eq!(zara_messages.len(), 1);
    assert_eq!(text(&zara_messages[0]["sender_display_name"]), "Ali Raza");

    // Marking read clears the unread count, for Zara only.
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/conversations/{conversation_id}/read"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, zara_conversations) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/conversations",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        zara_conversations.as_array().expect("array")[0]["unread_count"],
        0
    );

    // Zara replies, and Ali is notified in-app.
    let (status, reply) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{conversation_id}/messages"),
        Some(&zara_token),
        Some(json!({"body": "Hi Ali!"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let (status, ali_notifications) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ali_notifications = ali_notifications.as_array().expect("array");
    assert!(
        ali_notifications
            .iter()
            .any(|n| text(&n["title"]) == "Zara Iqbal" && text(&n["body"]) == "Hi Ali!"),
        "{ali_notifications:?}"
    );
}
