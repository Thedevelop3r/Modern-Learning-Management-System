//! Suspending or reactivating an organisation from the platform console
//! invalidates `lms-api`'s cached tenant record immediately over NATS,
//! instead of every process waiting out the 60s cache TTL (PLAN.md §4,
//! §4.4). Requires Docker.

use crate::common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn insert_platform_admin(env: &TestEnv, email: &str) {
    let password_hash = mlms_auth::hash_password(PASSWORD).expect("hash");
    sqlx::query(
        "INSERT INTO platform_staff (id, email, display_name, password_hash) \
         VALUES ($1, $2, 'Admin', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(email)
    .bind(password_hash)
    .execute(&env.control)
    .await
    .expect("insert platform staff");
}

async fn platform_admin_token(env: &TestEnv, email: &str) -> String {
    insert_platform_admin(env, email).await;
    let (status, body) = send(
        &env.platform,
        Request::post("/v1/platform/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": email, "password": PASSWORD }).to_string(),
            ))
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["access_token"]
        .as_str()
        .expect("access token")
        .to_owned()
}

/// Polls `attempt` until it returns `expected` or the budget runs out —
/// NATS delivery and the subscriber's own processing are async, so the
/// registry doesn't forget the cached record the instant `suspend` returns.
async fn eventually(expected: StatusCode, mut attempt: impl AsyncFnMut() -> StatusCode) {
    for _ in 0..50 {
        if attempt().await == expected {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("did not reach {expected} within the time budget");
}

#[tokio::test]
async fn suspension_and_reactivation_are_reflected_without_waiting_for_the_cache_ttl() {
    let env = TestEnv::start().await;
    let (host, _) = env.organization("acme", "owner@acme.example").await;
    let org_id: Uuid = sqlx::query_scalar("SELECT id FROM organizations WHERE slug = 'acme'")
        .fetch_one(&env.control)
        .await
        .expect("org id");
    let admin_token = platform_admin_token(&env, "ops@modernlms.internal").await;

    // `organization()` already logged in once, caching the record as active.
    let login = || {
        call(
            &env.lms,
            Method::POST,
            &host,
            "/v1/auth/login",
            None,
            Some(json!({ "email": "owner@acme.example", "password": PASSWORD })),
        )
    };
    let (status, _) = login().await;
    assert_eq!(
        status,
        StatusCode::OK,
        "sanity check: active before suspending"
    );

    let (status, _) = send(
        &env.platform,
        Request::post(format!("/v1/platform/organizations/{org_id}/suspend").as_str())
            .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "reason": "testing invalidation" }).to_string(),
            ))
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    eventually(StatusCode::FORBIDDEN, async || login().await.0).await;

    let (status, _) = send(
        &env.platform,
        Request::post(format!("/v1/platform/organizations/{org_id}/reactivate").as_str())
            .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    eventually(StatusCode::OK, async || login().await.0).await;
}
