//! Live class v2 features (PLAN.md §6): co-hosts and a waiting room gate
//! `live_sessions.rs`'s own join flow; polls, a shared whiteboard and
//! breakout rooms are new session-scoped resources -- against a real
//! database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

async fn admit_login(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    env: &TestEnv,
    first: &str,
    username: &str,
) -> (String, String) {
    let (status, admitted) = call(
        lms,
        Method::POST,
        host,
        "/v1/students",
        Some(owner),
        Some(json!({"first_name": first, "last_name": "Test"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let user_id = text(&admitted["student"]["user_id"]);
    let temp = text(&admitted["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    (user_id, env.login(host, username).await)
}

/// Shared fixture: a course/term/offering/section, returning its id.
async fn section_fixture(lms: &axum::Router, host: &str, owner: &str) -> String {
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.to_owned(), uri.to_owned(), token.to_owned());
        let lms = lms.clone();
        async move { call(&lms, method, &host, &uri, Some(&token), body).await }
    };
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        owner,
        Some(json!({"code": "CS101", "title": "Programming Fundamentals"})),
    )
    .await;
    let course_id = text(&course["id"]);
    let (_, year) = send(
        Method::POST,
        "/v1/academic-years",
        owner,
        Some(json!({
            "name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    let year_id = text(&year["id"]);
    let (_, term) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        owner,
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term_id = text(&term["id"]);
    let (_, offering) = send(
        Method::POST,
        "/v1/offerings",
        owner,
        Some(json!({"course_id": course_id, "term_id": term_id})),
    )
    .await;
    let offering_id = text(&offering["id"]);
    let (status, section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        owner,
        Some(json!({"code": "A"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    text(&section["id"])
}

#[tokio::test]
async fn cohosts_and_waiting_room_gate_joining() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    let section_id = section_fixture(lms, &host, &owner).await;
    let (alice_id, alice_token) =
        admit_login(lms, &host, &owner, &env, "Alice", "alice.test").await;
    let (bob_id, bob_token) = admit_login(lms, &host, &owner, &env, "Bob", "bob.test").await;
    let (_, zara_token) = admit_login(lms, &host, &owner, &env, "Zara", "zara.test").await;
    for user_id in [&alice_id, &bob_id] {
        let (status, _) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/enrollments"),
            &owner,
            Some(json!({"student_user_id": user_id})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    // A wide window (well before and after "now") so join succeeds
    // regardless of when this test runs; only co-hosts and the waiting
    // room are under test here.
    let (_, session) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/live-sessions"),
        &owner,
        Some(json!({
            "title": "Week 1", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z"
        })),
    )
    .await;
    let session_id = text(&session["id"]);
    let join_uri = format!("/v1/live-sessions/{session_id}/join");
    let cohosts_uri = format!("/v1/live-sessions/{session_id}/cohosts");

    // Only a section-level host may manage co-hosts.
    let (status, _) = send(
        Method::POST,
        &cohosts_uri,
        &alice_token,
        Some(json!({"user_id": bob_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = send(
        Method::POST,
        &cohosts_uri,
        &owner,
        Some(json!({"user_id": bob_id})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, list) = send(Method::GET, &cohosts_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().expect("array").len(), 1);
    assert_eq!(list[0]["display_name"], "Bob Test");

    // A co-host joins as host, even without live_session.host at the
    // section.
    let (status, joined) = send(Method::POST, &join_uri, &bob_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(joined["role"], "host");

    // Removing the co-host demotes them back to an ordinary enrolled
    // viewer.
    let (status, _) = send(
        Method::DELETE,
        &format!("{cohosts_uri}/{bob_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, joined) = send(Method::POST, &join_uri, &bob_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(joined["role"], "viewer");

    // A second session with a waiting room.
    let (_, lobby_session) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/live-sessions"),
        &owner,
        Some(json!({
            "title": "Week 2", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z",
            "lobby_enabled": true
        })),
    )
    .await;
    let lobby_id = text(&lobby_session["id"]);
    let lobby_join_uri = format!("/v1/live-sessions/{lobby_id}/join");
    let waiting_uri = format!("/v1/live-sessions/{lobby_id}/waiting");

    // Not enrolled at all: refused outright, never even queued.
    let (status, _) = send(Method::POST, &lobby_join_uri, &zara_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Enrolled: placed in the lobby, twice in a row is still just pending.
    let (status, body) = send(Method::POST, &lobby_join_uri, &alice_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body["status"], "pending");
    let (status, _) = send(Method::POST, &lobby_join_uri, &alice_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Only a host or co-host sees or decides the queue.
    let (status, _) = send(Method::GET, &waiting_uri, &alice_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, waiting) = send(Method::GET, &waiting_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(waiting.as_array().expect("array").len(), 1);
    assert_eq!(waiting[0]["display_name"], "Alice Test");

    // Denying: the client's next join attempt is refused, not re-queued.
    let (status, _) = send(
        Method::POST,
        &format!("{waiting_uri}/{alice_id}/deny"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = send(Method::POST, &lobby_join_uri, &alice_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Deciding an unknown or already-decided request 404s.
    let (status, _) = send(
        Method::POST,
        &format!("{waiting_uri}/{alice_id}/admit"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A third session: the admit path actually lets the client in.
    let (_, third_session) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/live-sessions"),
        &owner,
        Some(json!({
            "title": "Week 3", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z",
            "lobby_enabled": true
        })),
    )
    .await;
    let third_id = text(&third_session["id"]);
    let third_join_uri = format!("/v1/live-sessions/{third_id}/join");
    let (status, _) = send(Method::POST, &third_join_uri, &alice_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let (status, _) = send(
        Method::POST,
        &format!("/v1/live-sessions/{third_id}/waiting/{alice_id}/admit"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, joined) = send(Method::POST, &third_join_uri, &alice_token, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(joined["role"], "viewer");
}

#[tokio::test]
async fn polls_whiteboard_and_breakout_rooms_are_session_scoped() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    let section_id = section_fixture(lms, &host, &owner).await;
    let (alice_id, alice_token) =
        admit_login(lms, &host, &owner, &env, "Alice", "alice.test").await;
    let (bob_id, bob_token) = admit_login(lms, &host, &owner, &env, "Bob", "bob.test").await;
    let (_, zara_token) = admit_login(lms, &host, &owner, &env, "Zara", "zara.test").await;
    for user_id in [&alice_id, &bob_id] {
        let (status, _) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/enrollments"),
            &owner,
            Some(json!({"student_user_id": user_id})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (_, session) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/live-sessions"),
        &owner,
        Some(json!({
            "title": "Week 1", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z"
        })),
    )
    .await;
    let session_id = text(&session["id"]);
    let polls_uri = format!("/v1/live-sessions/{session_id}/polls");
    let whiteboard_uri = format!("/v1/live-sessions/{session_id}/whiteboard");
    let breakouts_uri = format!("/v1/live-sessions/{session_id}/breakout-rooms");

    // Polls: only a host may open one; validation; voting and re-voting;
    // an outsider can't vote; closing stops further votes.
    let (status, _) = send(
        Method::POST,
        &polls_uri,
        &alice_token,
        Some(json!({"question": "Which topic?", "options": ["A", "B"]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::POST,
        &polls_uri,
        &owner,
        Some(json!({"question": "", "options": ["A", "B"]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = send(
        Method::POST,
        &polls_uri,
        &owner,
        Some(json!({"question": "Which topic?", "options": ["Only one"]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, poll) = send(
        Method::POST,
        &polls_uri,
        &owner,
        Some(json!({"question": "Which topic next?", "options": ["Loops", "Functions"]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{poll}");
    assert_eq!(poll["is_open"], true);
    assert_eq!(poll["options"][0]["votes"], 0);
    let poll_id = text(&poll["id"]);

    let (status, _) = send(
        Method::POST,
        &format!("/v1/polls/{poll_id}/vote"),
        &zara_token,
        Some(json!({"option_index": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, voted) = send(
        Method::POST,
        &format!("/v1/polls/{poll_id}/vote"),
        &alice_token,
        Some(json!({"option_index": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{voted}");
    assert_eq!(voted["options"][1]["votes"], 1);
    assert_eq!(voted["my_vote"], 1);

    // Changing her mind moves the vote, not adds a second one.
    let (status, revoted) = send(
        Method::POST,
        &format!("/v1/polls/{poll_id}/vote"),
        &alice_token,
        Some(json!({"option_index": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(revoted["options"][0]["votes"], 1);
    assert_eq!(revoted["options"][1]["votes"], 0);

    let (status, _) = send(
        Method::POST,
        &format!("/v1/polls/{poll_id}/vote"),
        &alice_token,
        Some(json!({"option_index": 9})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, closed) = send(
        Method::POST,
        &format!("/v1/polls/{poll_id}/close"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(closed["is_open"], false);
    let (status, _) = send(
        Method::POST,
        &format!("/v1/polls/{poll_id}/vote"),
        &bob_token,
        Some(json!({"option_index": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, list) = send(Method::GET, &polls_uri, &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().expect("array").len(), 1);

    // Whiteboard: anyone who can view draws; an outsider can't; only a
    // host clears it.
    let (status, stroke) = send(
        Method::POST,
        &whiteboard_uri,
        &alice_token,
        Some(json!({"data": {"points": [[0, 0], [10, 10]], "color": "#ff0000"}})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{stroke}");
    let (status, _) = send(
        Method::POST,
        &whiteboard_uri,
        &zara_token,
        Some(json!({"data": {"points": []}})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, oversized) = send(
        Method::POST,
        &whiteboard_uri,
        &alice_token,
        Some(json!({"data": {"blob": "x".repeat(100_000)}})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{oversized}");
    let (status, strokes) = send(Method::GET, &whiteboard_uri, &bob_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(strokes.as_array().expect("array").len(), 1);
    let (status, _) = send(Method::DELETE, &whiteboard_uri, &alice_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(Method::DELETE, &whiteboard_uri, &owner, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, strokes) = send(Method::GET, &whiteboard_uri, &bob_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(strokes.as_array().expect("array").is_empty());

    // Breakout rooms: only a host assigns; validation; a participant may
    // only join their own room, a host may visit any.
    let (status, _) = send(
        Method::PUT,
        &breakouts_uri,
        &alice_token,
        Some(json!({"assignments": [{"user_id": alice_id, "room_number": 1}]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::PUT,
        &breakouts_uri,
        &owner,
        Some(json!({"assignments": [{"user_id": alice_id, "room_number": 0}]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = send(
        Method::PUT,
        &breakouts_uri,
        &owner,
        Some(json!({"assignments": [
            {"user_id": alice_id, "room_number": 1},
            {"user_id": alice_id, "room_number": 2}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, assignments) = send(
        Method::PUT,
        &breakouts_uri,
        &owner,
        Some(json!({"assignments": [{"user_id": alice_id, "room_number": 1}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assignments}");
    assert_eq!(assignments.as_array().expect("array").len(), 1);

    let (status, mine) = send(
        Method::GET,
        &format!("{breakouts_uri}/mine"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine, 1);
    let (status, mine) = send(
        Method::GET,
        &format!("{breakouts_uri}/mine"),
        &bob_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine, Value::Null);

    let (status, joined) = send(
        Method::POST,
        &format!("{breakouts_uri}/1/join"),
        &alice_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(joined["room"], format!("{session_id}-breakout-1"));
    assert_eq!(joined["role"], "viewer");

    let (status, _) = send(
        Method::POST,
        &format!("{breakouts_uri}/2/join"),
        &alice_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The owner may visit a room they weren't assigned to, as host.
    let (status, visited) = send(
        Method::POST,
        &format!("{breakouts_uri}/2/join"),
        &owner,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{visited}");
    assert_eq!(visited["role"], "host");

    let (status, _) = send(Method::DELETE, &breakouts_uri, &owner, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, mine) = send(
        Method::GET,
        &format!("{breakouts_uri}/mine"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine, Value::Null);
    let (status, _) = send(
        Method::POST,
        &format!("{breakouts_uri}/1/join"),
        &alice_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
