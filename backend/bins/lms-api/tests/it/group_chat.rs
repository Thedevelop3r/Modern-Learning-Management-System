//! Group chat (PLAN.md §6's "& group" half of the chat bullet): three
//! or more people in a named conversation, membership managed by whoever
//! created it, everyone else limited to leaving voluntarily -- against a
//! real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn a_group_is_created_managed_and_stays_private_to_its_members() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gcs", "owner@gcs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    let make_teacher = |first: &'static str, last: &'static str, email: &'static str| {
        let owner = owner.clone();
        let send = &send;
        async move {
            let (status, staff) = send(
                Method::POST,
                "/v1/staff",
                &owner,
                Some(json!({
                    "first_name": first, "last_name": last, "email": email,
                    "roles": [{"role": "teacher"}]
                })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{staff}");
            staff
        }
    };
    let ali = make_teacher("Ali", "Raza", "ali.teacher@example.com").await;
    let basit = make_teacher("Basit", "Sheikh", "basit.teacher@example.com").await;
    let sana = make_teacher("Sana", "Malik", "sana.teacher@example.com").await;
    let hina = make_teacher("Hina", "Yousaf", "hina.teacher@example.com").await;
    let basit_user_id = text(&basit["staff"]["user_id"]);
    let sana_user_id = text(&sana["staff"]["user_id"]);
    let hina_user_id = text(&hina["staff"]["user_id"]);

    for (login, temp) in [
        ("ali.teacher@example.com", text(&ali["temporary_password"])),
        (
            "basit.teacher@example.com",
            text(&basit["temporary_password"]),
        ),
        (
            "sana.teacher@example.com",
            text(&sana["temporary_password"]),
        ),
        (
            "hina.teacher@example.com",
            text(&hina["temporary_password"]),
        ),
    ] {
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
    let ali_token = env.login(&host, "ali.teacher@example.com").await;
    let basit_token = env.login(&host, "basit.teacher@example.com").await;
    let sana_token = env.login(&host, "sana.teacher@example.com").await;
    let hina_token = env.login(&host, "hina.teacher@example.com").await;

    // A blank name, and too few other members, are both rejected.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"participant_user_ids": [basit_user_id, sana_user_id], "name": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "blank name");
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"participant_user_ids": [basit_user_id], "name": "Too small"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "only one other member"
    );
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"recipient_user_id": basit_user_id, "participant_user_ids": [sana_user_id], "name": "Both set"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "recipient and participants both set"
    );

    // Ali creates a real group with Basit and Sana (Hina is left out).
    let (status, group) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({
            "participant_user_ids": [basit_user_id, sana_user_id],
            "name": "Science Dept"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{group}");
    let group_id = text(&group["id"]);
    assert_eq!(text(&group["kind"]), "group");
    assert_eq!(text(&group["display_name"]), "Science Dept");
    assert!(group["other_user_id"].is_null());

    // Hina is nobody here: no access to the group or its messages.
    let (status, hina_conversations) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/conversations",
        Some(&hina_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(hina_conversations.as_array().expect("array").is_empty());
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/conversations/{group_id}/messages"),
        Some(&hina_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Sana sends a message; both Ali and Basit see it in the thread.
    let (status, message) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{group_id}/messages"),
        Some(&sana_token),
        Some(json!({"body": "Meeting at 3pm"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{message}");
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
    let basit_conversations = basit_conversations.as_array().expect("array");
    assert_eq!(basit_conversations.len(), 1);
    assert_eq!(
        text(&basit_conversations[0]["last_message_body"]),
        "Meeting at 3pm"
    );
    assert_eq!(
        text(&basit_conversations[0]["display_name"]),
        "Science Dept"
    );

    // Only the creator (Ali) can add a member; Basit, a mere member, can't.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{group_id}/participants"),
        Some(&basit_token),
        Some(json!({"user_id": hina_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "not the creator");
    let (status, added) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{group_id}/participants"),
        Some(&ali_token),
        Some(json!({"user_id": hina_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(text(&added["display_name"]), "Hina Yousaf");
    // Adding the same member again conflicts.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{group_id}/participants"),
        Some(&ali_token),
        Some(json!({"user_id": hina_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "already a member");

    // Hina, now a member, sees the group's full history including
    // Sana's earlier message.
    let (status, hina_messages) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/conversations/{group_id}/messages"),
        Some(&hina_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(hina_messages.as_array().expect("array").len(), 1);
    let (status, participants) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/conversations/{group_id}/participants"),
        Some(&hina_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(participants.as_array().expect("array").len(), 4);

    // Basit, a mere member, can't remove Sana...
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/conversations/{group_id}/participants/{sana_user_id}"),
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "not the creator");
    // ...but can always leave on his own.
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/conversations/{group_id}/participants/{basit_user_id}"),
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Now that he's left, Basit no longer sees the group at all.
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

    // The creator (Ali) can remove someone else outright.
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/conversations/{group_id}/participants/{sana_user_id}"),
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Removing someone who's already gone 404s.
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/conversations/{group_id}/participants/{sana_user_id}"),
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A direct conversation can't have members added or removed.
    let (status, direct) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/conversations",
        Some(&ali_token),
        Some(json!({"recipient_user_id": hina_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{direct}");
    let direct_id = text(&direct["id"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/conversations/{direct_id}/participants"),
        Some(&ali_token),
        Some(json!({"user_id": basit_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "not a group");
}
