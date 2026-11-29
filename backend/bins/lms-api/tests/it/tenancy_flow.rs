//! End-to-end tenancy slice: signup → provisioning → host-based tenant
//! resolution → login → /v1/me, including cross-tenant token rejection —
//! against a real database, see `common::TestEnv` (a real Docker Postgres/
//! MinIO/NATS stack, or the no-Docker local-Postgres/fake-S3/local-NATS
//! fallback, whichever is available — `TestEnv::start` picks
//! automatically).

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};

use crate::common;
use common::{PASSWORD, PLATFORM_DOMAIN, TestEnv, call, send, verification_token};

const HPS_HOST: &str = "hps.modernlms.test";

fn signup_body(slug: &str, name: &str, email: &str) -> Value {
    json!({
        "organization": {
            "name": name,
            "slug": slug,
            "kind": "school",
            "country_code": "PK",
            "timezone": "Asia/Karachi",
            "default_locale": "en",
            "size_band": "101-500",
            "contact_phone": "+92-42-1234567"
        },
        "admin": {
            "display_name": "Sara Khan",
            "email": email,
            "password": PASSWORD
        },
        "accept_terms": true,
        "accept_dpa": true
    })
}

async fn tenant_get(
    env: &TestEnv,
    host: &str,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, Value) {
    call(&env.lms, Method::GET, host, uri, token, None).await
}

#[tokio::test]
async fn signup_provision_resolve_and_login() {
    let env = TestEnv::start().await;
    assert_eq!(env.settings.platform_domain, PLATFORM_DOMAIN);

    // 1. Signup is accepted and waits for the admin to verify their email.
    let (status, body) = env
        .platform_post(
            "/v1/signup",
            signup_body("hps", "High Physics School", "Sara.Khan@hps.edu.pk"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body["status"], "pending_verification");
    assert_eq!(body["url"], "https://hps.modernlms.test");

    // The same address cannot be taken twice.
    let (status, _) = env
        .platform_post(
            "/v1/signup",
            signup_body("hps", "Another School", "x@y.com"),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Nothing is provisioned, and the host serves nothing, until the email is verified.
    assert!(!env.provisioner.run_once().await.expect("idle provisioner"));
    let (status, _) = tenant_get(&env, HPS_HOST, "/v1/public/tenant-config", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = env
        .platform_post(
            "/v1/signup/verify",
            json!({ "token": verification_token(&env.outbox, "sara.khan@hps.edu.pk") }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "provisioning");

    // 2. Until provisioned, the tenant host answers 503.
    let (status, _) = tenant_get(&env, HPS_HOST, "/v1/public/tenant-config", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    // 3. The provisioner creates the database, bucket and first admin.
    assert!(env.provisioner.run_once().await.expect("provision hps"));
    let (status, body) = send(
        &env.platform,
        Request::get("/v1/organizations/hps/status")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "active");

    let bucket: String = sqlx::query_scalar(
        "SELECT bucket FROM tenant_resources WHERE database_name LIKE 'tenant_%'",
    )
    .fetch_one(&env.control)
    .await
    .expect("bucket name");
    mlms_storage::client(&env.settings.object_storage)
        .head_bucket()
        .bucket(&bucket)
        .send()
        .await
        .expect("tenant bucket exists");

    // Without `object_storage.kms` configured (the test default),
    // `ensure_tenant_bucket_key` is a
    // no-op and leaves the new column untouched rather than writing a
    // placeholder.
    let bucket_kms_key_id: Option<String> =
        sqlx::query_scalar("SELECT bucket_kms_key_id FROM tenant_resources WHERE bucket = $1")
            .bind(&bucket)
            .fetch_one(&env.control)
            .await
            .expect("bucket_kms_key_id column");
    assert_eq!(bucket_kms_key_id, None);

    // 4. The host resolves to the organisation.
    let (status, body) = tenant_get(&env, HPS_HOST, "/v1/public/tenant-config", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "High Physics School");
    assert_eq!(body["slug"], "hps");

    let (status, _) = tenant_get(
        &env,
        "unknown.modernlms.test",
        "/v1/public/tenant-config",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 5. Login: wrong password and unknown user are indistinguishable.
    let (status, _) = call(
        &env.lms,
        Method::POST,
        HPS_HOST,
        "/v1/auth/login",
        None,
        Some(json!({"email": "sara.khan@hps.edu.pk", "password": "wrong password!"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &env.lms,
        Method::POST,
        HPS_HOST,
        "/v1/auth/login",
        None,
        Some(json!({"email": "nobody@hps.edu.pk", "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = call(
        &env.lms,
        Method::POST,
        HPS_HOST,
        "/v1/auth/login",
        None,
        Some(json!({"email": " SARA.KHAN@hps.edu.pk ", "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let token = body["access_token"].as_str().expect("token").to_owned();

    // 6. /v1/me requires a token and returns the owner.
    let (status, _) = tenant_get(&env, HPS_HOST, "/v1/me", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = tenant_get(&env, HPS_HOST, "/v1/me", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["email"], "sara.khan@hps.edu.pk");
    assert_eq!(body["roles"], json!(["owner"]));
    assert_eq!(body["organization"]["name"], "High Physics School");

    // 7. Joining a live room issues a room token bound to this organisation.
    let join_uri = "/v1/live/rooms/physics-9a/join";
    let (status, _) = call(
        &env.lms,
        Method::POST,
        HPS_HOST,
        join_uri,
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = call(
        &env.lms,
        Method::POST,
        HPS_HOST,
        join_uri,
        Some(&token),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["role"], "host");
    assert_eq!(
        body["signalling_url"],
        env.settings.live.signalling_url.as_str()
    );
    assert_eq!(body["ice_servers"].as_array().map(Vec::len), Some(2));
    let room_keys = mlms_live::RoomTokenKeys::new(
        env.settings.live.room_token_secret.as_bytes(),
        std::time::Duration::from_secs(60),
    );
    let claims = room_keys
        .verify(body["token"].as_str().expect("room token"))
        .expect("valid room token");
    assert_eq!(claims.room, "physics-9a");
    assert_eq!(claims.name, "Sara Khan");
    assert!(claims.room_key().ends_with("/physics-9a"));

    let (status, _) = call(
        &env.lms,
        Method::POST,
        HPS_HOST,
        "/v1/live/rooms/Not%20Valid/join",
        Some(&token),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // 8. A second organisation is isolated: its host rejects the first one's token.
    let (status, _) = env
        .platform_post(
            "/v1/signup",
            signup_body("city-college", "City College", "admin@citycollege.edu"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let (status, _) = env
        .platform_post(
            "/v1/signup/verify",
            json!({ "token": verification_token(&env.outbox, "admin@citycollege.edu") }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        env.provisioner
            .run_once()
            .await
            .expect("provision city-college")
    );
    assert!(!env.provisioner.run_once().await.expect("idle provisioner"));

    let city = "city-college.modernlms.test";
    let (status, _) = tenant_get(&env, city, "/v1/me", Some(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &env.lms,
        Method::POST,
        city,
        "/v1/auth/login",
        None,
        Some(json!({"email": "sara.khan@hps.edu.pk", "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_trusted_forwarded_host_selects_the_tenant() {
    // The web app's own server routes reach lms-api by a service name that
    // can't carry a tenant (`lms-api:8080` under Compose), so they name the
    // organisation in `X-Forwarded-Host` instead.
    let env = TestEnv::start_with(|settings| settings.http.trust_forwarded_host = true).await;
    let (host, _) = env.organization("fwd", "owner@fwd.edu.pk").await;

    let forwarded = |forwarded_host: &str| {
        Request::get("/v1/public/tenant-config")
            .header(header::HOST, "lms-api:8080")
            .header("x-forwarded-host", forwarded_host)
            .body(Body::empty())
            .expect("request")
    };
    let (status, body) = send(&env.lms, forwarded(&host)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["slug"], "fwd");

    let (status, _) = send(&env.lms, forwarded("nobody.modernlms.test")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_untrusted_forwarded_host_is_ignored() {
    let env = TestEnv::start().await;
    let (host, _) = env.organization("nofwd", "owner@nofwd.edu.pk").await;
    let (status, _) = send(
        &env.lms,
        Request::get("/v1/public/tenant-config")
            .header(header::HOST, "lms-api:8080")
            .header("x-forwarded-host", host.as_str())
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
