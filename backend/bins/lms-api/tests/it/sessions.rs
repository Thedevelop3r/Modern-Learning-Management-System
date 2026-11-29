//! Sessions against real Postgres: refresh token rotation and reuse
//! detection, remote sign-out, logout, and sessions ended by password
//! changes, admin resets and suspension. Requires Docker.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, TestEnv, call, send};
use serde_json::{Value, json};
use uuid::Uuid;

#[tokio::test]
async fn sessions_rotate_refresh_tokens_and_revoke() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("sps", "owner@sps.edu.pk").await;
    let (other_host, _) = env.organization("gps", "owner@gps.edu.pk").await;
    let db = env.tenant_db(&host).await;
    let lms = &env.lms;
    let text = |value: &Value| value.as_str().expect("string").to_owned();
    let get = |uri: &'static str, token: String| {
        let host = host.clone();
        async move {
            call(lms, Method::GET, &host, uri, Some(&token), None)
                .await
                .0
        }
    };
    let post = |uri: &'static str, token: Option<String>, body: Option<Value>| {
        let host = host.clone();
        async move { call(lms, Method::POST, &host, uri, token.as_deref(), body).await }
    };
    let login = |login: &'static str, password: &'static str| {
        let host = host.clone();
        async move {
            let body = json!({ "login": login, "password": password });
            call(lms, Method::POST, &host, "/v1/auth/login", None, Some(body)).await
        }
    };
    let refresh = |host: String, token: String| async move {
        let body = json!({ "refresh_token": token });
        call(
            lms,
            Method::POST,
            &host,
            "/v1/auth/refresh",
            None,
            Some(body),
        )
        .await
    };

    // Two more sign-ins: a laptop and a phone that names itself.
    let (status, laptop) = login("owner@sps.edu.pk", PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{laptop}");
    assert_eq!(laptop["token_type"], "Bearer");
    assert_eq!(laptop["refresh_expires_in"], 30 * 24 * 3600);
    assert_eq!(text(&laptop["refresh_token"]).len(), 43);
    let (status, phone) = send(
        lms,
        Request::post("/v1/auth/login")
            .header(header::HOST, &host)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::USER_AGENT, "ModernLMS/1.0 (Android 15)")
            .body(Body::from(
                json!({ "login": "owner@sps.edu.pk", "password": PASSWORD }).to_string(),
            ))
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{phone}");

    let (status, sessions) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/sessions",
        Some(&text(&laptop["access_token"])),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sessions}");
    let sessions = sessions.as_array().expect("sessions").clone();
    assert_eq!(
        sessions.len(),
        3,
        "the harness login, the laptop and the phone"
    );
    let current: Vec<&Value> = sessions.iter().filter(|s| s["current"] == true).collect();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0]["id"], laptop["session_id"]);
    assert!(
        sessions
            .iter()
            .any(|s| s["id"] == phone["session_id"]
                && s["user_agent"] == "ModernLMS/1.0 (Android 15)")
    );

    // Refreshing rotates the refresh token within the same session.
    let (status, rotated) = refresh(host.clone(), text(&laptop["refresh_token"])).await;
    assert_eq!(status, StatusCode::OK, "{rotated}");
    assert_eq!(rotated["session_id"], laptop["session_id"]);
    assert_ne!(rotated["refresh_token"], laptop["refresh_token"]);
    assert_eq!(
        get("/v1/me", text(&rotated["access_token"])).await,
        StatusCode::OK
    );
    assert_eq!(
        get("/v1/me", text(&laptop["access_token"])).await,
        StatusCode::OK
    );

    // Refresh tokens only work at their own organisation.
    let (status, _) = refresh(other_host.clone(), text(&rotated["refresh_token"])).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = refresh(host.clone(), "not-a-token".to_owned()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Presenting the replaced token again revokes the whole session.
    let (status, _) = refresh(host.clone(), text(&laptop["refresh_token"])).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        get("/v1/me", text(&rotated["access_token"])).await,
        StatusCode::UNAUTHORIZED
    );
    let (status, _) = refresh(host.clone(), text(&rotated["refresh_token"])).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the newest token died with it"
    );

    // Remote sign-out of the phone.
    let phone_session = text(&phone["session_id"]);
    let revoke_uri = format!("/v1/me/sessions/{phone_session}");
    let (status, _) = call(lms, Method::DELETE, &host, &revoke_uri, Some(&owner), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        get("/v1/me", text(&phone["access_token"])).await,
        StatusCode::UNAUTHORIZED
    );
    let (status, _) = refresh(host.clone(), text(&phone["refresh_token"])).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(lms, Method::DELETE, &host, &revoke_uri, Some(&owner), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/me/sessions/{}", Uuid::now_v7()),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Logging out ends the session making the request.
    let (status, _) = post("/v1/auth/logout", Some(owner.clone()), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(get("/v1/me", owner.clone()).await, StatusCode::UNAUTHORIZED);

    // Changing a password keeps the session that changed it and ends the rest.
    let (_, desk) = login("owner@sps.edu.pk", PASSWORD).await;
    let (_, tablet) = login("owner@sps.edu.pk", PASSWORD).await;
    let desk_token = text(&desk["access_token"]);
    let new_password = "a much longer passphrase";
    let (status, problem) = post(
        "/v1/auth/change-password",
        Some(desk_token.clone()),
        Some(json!({ "current_password": PASSWORD, "new_password": new_password })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{problem}");
    assert_eq!(get("/v1/me", desk_token.clone()).await, StatusCode::OK);
    assert_eq!(
        get("/v1/me", text(&tablet["access_token"])).await,
        StatusCode::UNAUTHORIZED
    );

    // An admin reset or a suspension signs the account out everywhere.
    let teacher = env
        .user_with_role(&host, "tariq@sps.edu.pk", "Tariq Aziz", "teacher")
        .await;
    let teacher_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind("tariq@sps.edu.pk")
        .fetch_one(&db)
        .await
        .expect("teacher");
    let (status, reset) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/users/{teacher_id}/reset-password"),
        Some(&desk_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    assert_eq!(get("/v1/me", teacher).await, StatusCode::UNAUTHORIZED);

    let temporary = text(&reset["temporary_password"]);
    let (status, temp_session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({ "login": "tariq@sps.edu.pk", "password": temporary })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{temp_session}");
    assert_eq!(temp_session["must_change_password"], true);
    let (status, refreshed) = refresh(host.clone(), text(&temp_session["refresh_token"])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(refreshed["must_change_password"], true);

    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/users/{teacher_id}/status"),
        Some(&desk_token),
        Some(json!({ "status": "suspended" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = refresh(host.clone(), text(&refreshed["refresh_token"])).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let reasons: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT revoked_reason FROM sessions WHERE revoked_reason IS NOT NULL \
         ORDER BY revoked_reason",
    )
    .fetch_all(&db)
    .await
    .expect("reasons");
    assert_eq!(
        reasons,
        [
            "logout",
            "password_changed",
            "password_reset",
            "refresh_reused",
            "revoked",
            "suspended"
        ]
    );
    let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT refresh_hash FROM sessions")
        .fetch_all(&db)
        .await
        .expect("hashes");
    assert!(
        stored.iter().all(|hash| hash.len() == 32),
        "only hashes are stored"
    );
}

/// A session that's lapsed (unused past `expires_at`) but never explicitly
/// revoked must stop authenticating ordinary requests too, not just refresh.
#[tokio::test]
async fn expired_sessions_stop_authenticating_ordinary_requests() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("sps2", "owner@sps2.edu.pk").await;
    let db = env.tenant_db(&host).await;
    let lms = &env.lms;

    let (status, _) = call(lms, Method::GET, &host, "/v1/me", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK);

    sqlx::query("UPDATE sessions SET expires_at = now() - interval '1 second'")
        .execute(&db)
        .await
        .expect("expire session");

    let (status, _) = call(lms, Method::GET, &host, "/v1/me", Some(&owner), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
