//! Live sessions as their own scheduled entity (PLAN.md §7), against a
//! real database: scheduling is gated by `live_session.host`, viewing by
//! enrolment (or that same permission), and joining by the session's own
//! time window unless the joiner is a host -- see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use uuid::Uuid;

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
) -> String {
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
    env.login(host, username).await
}

#[tokio::test]
async fn scheduling_viewing_and_joining_a_live_session() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // Course, term, two offerings/sections.
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS101", "title": "Programming Fundamentals"})),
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
    let (status, other_section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        &owner,
        Some(json!({"code": "B"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{other_section}");
    let other_section_id = text(&other_section["id"]);

    let teacher = env
        .user_with_role(&host, "teacher@lgs.edu.pk", "Teacher T", "teacher")
        .await;

    let alice_token = admit_login(lms, &host, &owner, &env, "Alice", "alice.test").await;
    let alice_id: String = {
        let (_, list) = send(Method::GET, "/v1/students", &owner, None).await;
        text(
            &list
                .as_array()
                .expect("array")
                .iter()
                .find(|s| s["display_name"] == "Alice Test")
                .expect("alice")["user_id"],
        )
    };
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": alice_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Zara is enrolled nowhere and has no live_session.host.
    let zara_token = admit_login(lms, &host, &owner, &env, "Zara", "zara.test").await;

    let live_sessions_uri = format!("/v1/sections/{section_id}/live-sessions");

    // A student can't schedule.
    let (status, _) = send(
        Method::POST,
        &live_sessions_uri,
        &zara_token,
        Some(json!({
            "title": "Week 1", "starts_at": "2020-01-01T09:00:00Z", "ends_at": "2100-01-01T09:45:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Validation: blank title, backwards window, unparseable timestamp.
    let (status, body) = send(
        Method::POST,
        &live_sessions_uri,
        &owner,
        Some(json!({"title": "  ", "starts_at": "2026-11-03T09:00:00Z", "ends_at": "2026-11-03T09:45:00Z"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = send(
        Method::POST,
        &live_sessions_uri,
        &owner,
        Some(json!({"title": "Week 1", "starts_at": "2026-11-03T09:45:00Z", "ends_at": "2026-11-03T09:00:00Z"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = send(
        Method::POST,
        &live_sessions_uri,
        &owner,
        Some(json!({"title": "Week 1", "starts_at": "not-a-time", "ends_at": "2026-11-03T09:45:00Z"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // A wide window (well before and after "now" whenever this test runs)
    // so the "currently joinable" checks below don't depend on the date.
    let (status, session) = send(
        Method::POST,
        &live_sessions_uri,
        &owner,
        Some(json!({
            "title": "Week 1: Intro", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(session["title"], "Week 1: Intro");
    assert_eq!(session["recording_enabled"], false);
    assert_eq!(session["lobby_enabled"], false);
    let session_id = text(&session["id"]);

    // A teacher (org-wide role, so covering any section) can also schedule.
    let (status, _) = send(
        Method::POST,
        &live_sessions_uri,
        &teacher,
        Some(json!({
            "title": "Week 2", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // A session in the past, and one in a section Alice isn't enrolled in.
    let (_, ended) = send(
        Method::POST,
        &live_sessions_uri,
        &owner,
        Some(json!({
            "title": "Long over", "starts_at": "2000-01-01T00:00:00Z", "ends_at": "2000-01-01T01:00:00Z"
        })),
    )
    .await;
    let ended_id = text(&ended["id"]);
    let (_, elsewhere) = send(
        Method::POST,
        &format!("/v1/sections/{other_section_id}/live-sessions"),
        &owner,
        Some(json!({
            "title": "Section B class", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z"
        })),
    )
    .await;
    let elsewhere_id = text(&elsewhere["id"]);

    // Not enrolled and no live_session.host: can't list or fetch.
    let (status, _) = send(Method::GET, &live_sessions_uri, &zara_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::GET,
        &format!("/v1/live-sessions/{session_id}"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Alice, actually enrolled, can list and fetch.
    let (status, list) = send(Method::GET, &live_sessions_uri, &alice_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().expect("array").len(), 3);
    let (status, fetched) = send(
        Method::GET,
        &format!("/v1/live-sessions/{session_id}"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched["title"], "Week 1: Intro");
    let (status, _) = send(
        Method::GET,
        "/v1/live-sessions/00000000-0000-0000-0000-000000000000",
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Updating: forbidden for Zara, real for the owner.
    let (status, _) = send(
        Method::PATCH,
        &format!("/v1/live-sessions/{session_id}"),
        &zara_token,
        Some(json!({
            "title": "Hijacked", "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, updated) = send(
        Method::PATCH,
        &format!("/v1/live-sessions/{session_id}"),
        &owner,
        Some(json!({
            "title": "Week 1: Intro (rescheduled)", "starts_at": "2020-01-01T00:00:00Z",
            "ends_at": "2100-01-01T00:00:00Z", "recording_enabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["title"], "Week 1: Intro (rescheduled)");
    assert_eq!(updated["recording_enabled"], true);

    // Alice's own upcoming sessions: the two in her own section that
    // haven't ended, never the one in section B, never the one long over.
    let (status, mine) = send(Method::GET, "/v1/me/live-sessions", &alice_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let mine = mine.as_array().expect("array");
    assert_eq!(mine.len(), 2, "{mine:?}");
    let mine_ids: Vec<String> = mine.iter().map(|s| text(&s["id"])).collect();
    assert!(mine_ids.contains(&session_id));
    assert!(!mine_ids.contains(&ended_id));
    assert!(!mine_ids.contains(&elsewhere_id));
    assert_eq!(mine[0]["section_code"], "A");
    assert_eq!(mine[0]["course_code"], "CS101");

    // Joining outside the window: too early, and too late.
    let (_, too_early_session) = send(
        Method::POST,
        &live_sessions_uri,
        &owner,
        Some(json!({
            "title": "Way ahead", "starts_at": "2099-01-01T00:00:00Z", "ends_at": "2099-01-01T01:00:00Z"
        })),
    )
    .await;
    let too_early_id = text(&too_early_session["id"]);
    let (status, body) = send(
        Method::POST,
        &format!("/v1/live-sessions/{too_early_id}/join"),
        &alice_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["detail"], "This class hasn't started yet");
    let (status, body) = send(
        Method::POST,
        &format!("/v1/live-sessions/{ended_id}/join"),
        &alice_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["detail"], "This class has ended");

    // A host bypasses the window entirely.
    let (status, joined) = send(
        Method::POST,
        &format!("/v1/live-sessions/{too_early_id}/join"),
        &owner,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(joined["role"], "host");
    assert_eq!(joined["room"], too_early_id);

    // Not enrolled, not a host: forbidden even inside the window.
    let (status, _) = send(
        Method::POST,
        &format!("/v1/live-sessions/{session_id}/join"),
        &zara_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Alice, enrolled, joins the currently-open session as a viewer, and
    // it auto-captures her attendance for today.
    let (status, joined) = send(
        Method::POST,
        &format!("/v1/live-sessions/{session_id}/join"),
        &alice_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(joined["role"], "viewer");
    assert_eq!(joined["room"], session_id);
    let tenant_db = env.tenant_db(&host).await;
    let captured: Option<String> = sqlx::query_scalar(
        "SELECT status FROM attendance_records \
         WHERE section_id = $1 AND student_user_id = $2 AND session_date = current_date",
    )
    .bind(section_id.parse::<Uuid>().expect("section uuid"))
    .bind(alice_id.parse::<Uuid>().expect("alice uuid"))
    .fetch_optional(&tenant_db)
    .await
    .expect("query");
    assert_eq!(captured.as_deref(), Some("present"));

    // Unknown session id.
    let (status, _) = send(
        Method::POST,
        "/v1/live-sessions/00000000-0000-0000-0000-000000000000/join",
        &alice_token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleting: forbidden for Zara, real for the owner.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/live-sessions/{session_id}"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/live-sessions/{session_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        Method::GET,
        &format!("/v1/live-sessions/{session_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
