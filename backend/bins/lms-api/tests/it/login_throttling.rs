//! Sign-in limits against real Postgres and MinIO: lockout with backoff per
//! login name (unknown names too, so nothing is enumerable), password-change
//! lockout, and per-IP limits for sign-in, refresh and signup behind a trusted
//! proxy. Requires Docker.

use crate::common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use common::{PASSWORD, TestEnv};
use serde_json::{Value, json};
use tower::ServiceExt;

const WRONG: &str = "not the right password";

/// A request that reached the service through one proxy, which appended the
/// client's address to a header the client had already filled in.
fn from_ip(ip: &str, host: &str, uri: &str, token: Option<&str>, body: &Value) -> Request<Body> {
    let mut builder = Request::post(uri)
        .header(header::HOST, host)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-forwarded-for", format!("203.0.113.9, {ip}"));
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    builder.body(Body::from(body.to_string())).expect("request")
}

/// Status, JSON body and `Retry-After` seconds.
async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value, Option<u64>) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let retry_after = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok());
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json, retry_after)
}

async fn login(
    env: &TestEnv,
    ip: &str,
    host: &str,
    login: &str,
    password: &str,
) -> (StatusCode, Value, Option<u64>) {
    let body = json!({ "login": login, "password": password });
    send(&env.lms, from_ip(ip, host, "/v1/auth/login", None, &body)).await
}

/// Sends attempts until one is refused with 429; returns how many got through.
async fn first_refusal<F, Fut>(mut attempt: F) -> usize
where
    F: FnMut(usize) -> Fut,
    Fut: std::future::Future<Output = (StatusCode, Value, Option<u64>)>,
{
    for i in 0..40 {
        let (status, body, _) = attempt(i).await;
        if status == StatusCode::TOO_MANY_REQUESTS {
            return i;
        }
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {i}: {body}");
    }
    panic!("never refused");
}

#[tokio::test]
async fn sign_in_is_throttled() {
    let env = TestEnv::start_with(|settings| {
        settings.http.trusted_proxy_hops = 1;
        settings.rate_limits.login_per_minute = 12;
        settings.rate_limits.refresh_per_minute = 2;
        settings.rate_limits.signup_per_hour = 1;
    })
    .await;
    let (host, owner_token) = env.organization("lock", "owner@lock.edu.pk").await;
    env.user_with_role(&host, "teacher@lock.edu.pk", "Teacher", "teacher")
        .await;
    let db = env.tenant_db(&host).await;

    // Five failures lock the login name; then even the right password is
    // refused, from any address and however the name is typed.
    for attempt in 1..=5 {
        let (status, _, _) = login(&env, "198.51.100.1", &host, "owner@lock.edu.pk", WRONG).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {attempt}");
    }
    let (status, body, retry_after) =
        login(&env, "198.51.100.2", &host, " OWNER@lock.edu.pk ", PASSWORD).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|d| d.contains("a minute"))
    );
    let retry_after = retry_after.expect("Retry-After");
    assert!((1..=60).contains(&retry_after), "{retry_after}");

    // A name no account has locks the same way.
    for _ in 1..=5 {
        let (status, _, _) = login(&env, "198.51.100.3", &host, "ghost@lock.edu.pk", WRONG).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, retry_after) =
        login(&env, "198.51.100.3", &host, "ghost@lock.edu.pk", WRONG).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(retry_after.is_some());

    // Other accounts are unaffected.
    let (status, body, _) =
        login(&env, "198.51.100.3", &host, "teacher@lock.edu.pk", PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // When the lock ends, another failure locks for twice as long.
    let expire = "UPDATE login_throttles SET locked_until = now() - interval '1 second' \
                  WHERE login = 'owner@lock.edu.pk'";
    sqlx::query(expire).execute(&db).await.expect("expire lock");
    let (status, _, _) = login(&env, "198.51.100.4", &host, "owner@lock.edu.pk", WRONG).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (failures, lock_secs): (i32, f64) = sqlx::query_as(
        "SELECT failures, EXTRACT(EPOCH FROM locked_until - now())::float8 \
         FROM login_throttles WHERE login = 'owner@lock.edu.pk'",
    )
    .fetch_one(&db)
    .await
    .expect("throttle row");
    assert_eq!(failures, 6);
    assert!((100.0..=120.0).contains(&lock_secs), "{lock_secs}");

    // After it ends, the right password works and the failures are forgotten.
    sqlx::query(expire).execute(&db).await.expect("expire lock");
    let (status, body, _) = login(&env, "198.51.100.4", &host, "owner@lock.edu.pk", PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM login_throttles WHERE login = 'owner@lock.edu.pk'",
    )
    .fetch_one(&db)
    .await
    .expect("count");
    assert_eq!(rows, 0);

    // Failures older than the window start the count again.
    for _ in 1..=4 {
        login(&env, "198.51.100.4", &host, "teacher@lock.edu.pk", WRONG).await;
    }
    sqlx::query(
        "UPDATE login_throttles SET last_failure_at = now() - interval '1 hour' \
         WHERE login = 'teacher@lock.edu.pk'",
    )
    .execute(&db)
    .await
    .expect("age failures");
    login(&env, "198.51.100.4", &host, "teacher@lock.edu.pk", WRONG).await;
    let (failures, locked): (i32, bool) = sqlx::query_as(
        "SELECT failures, locked_until IS NOT NULL FROM login_throttles \
         WHERE login = 'teacher@lock.edu.pk'",
    )
    .fetch_one(&db)
    .await
    .expect("throttle row");
    assert_eq!((failures, locked), (1, false));

    // Guessing the current password in a password change locks it too.
    let change = |current: &str| json!({ "current_password": current, "new_password": "a brand new password 42" });
    for _ in 1..=5 {
        let (status, _, _) = send(
            &env.lms,
            from_ip(
                "198.51.100.5",
                &host,
                "/v1/auth/change-password",
                Some(&owner_token),
                &change(WRONG),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _, _) = send(
        &env.lms,
        from_ip(
            "198.51.100.5",
            &host,
            "/v1/auth/change-password",
            Some(&owner_token),
            &change(PASSWORD),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    // Per address: 12 sign-ins a minute, refilling one every 5 seconds. The
    // proxy's entry counts, not the one the client wrote, so every address
    // above had its own allowance.
    let first_refused = first_refusal(|i| {
        let (env, host) = (&env, &host);
        async move {
            login(
                env,
                "198.51.100.6",
                host,
                &format!("nobody{i}@lock.edu.pk"),
                WRONG,
            )
            .await
        }
    })
    .await;
    assert!(
        first_refused >= 12,
        "refused after {first_refused} sign-ins"
    );
    let (status, body, retry_after) =
        login(&env, "198.51.100.6", &host, "teacher@lock.edu.pk", PASSWORD).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(retry_after.is_some_and(|secs| (1..=60).contains(&secs)));
    let (status, _, _) = login(&env, "198.51.100.7", &host, "teacher@lock.edu.pk", PASSWORD).await;
    assert_eq!(status, StatusCode::OK);

    // IPv6 clients share an allowance per /64.
    let first_refused = first_refusal(|i| {
        let (env, host) = (&env, &host);
        async move {
            login(
                env,
                &format!("2001:db8:1:2::{i:x}"),
                host,
                &format!("v6-{i}@lock.edu.pk"),
                WRONG,
            )
            .await
        }
    })
    .await;
    assert!(
        first_refused >= 12,
        "refused after {first_refused} sign-ins"
    );
    let (status, _, _) = login(
        &env,
        "2001:db8:1:2:ffff::1",
        &host,
        "teacher@lock.edu.pk",
        PASSWORD,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _, _) = login(
        &env,
        "2001:db8:1:3::1",
        &host,
        "teacher@lock.edu.pk",
        PASSWORD,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Refresh: two a minute per address here.
    let (_, body, _) = login(&env, "198.51.100.8", &host, "teacher@lock.edu.pk", PASSWORD).await;
    let mut refresh_token = body["refresh_token"].as_str().expect("refresh").to_owned();
    for _ in 0..2 {
        let (status, body, _) = send(
            &env.lms,
            from_ip(
                "198.51.100.9",
                &host,
                "/v1/auth/refresh",
                None,
                &json!({ "refresh_token": refresh_token }),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        refresh_token = body["refresh_token"].as_str().expect("refresh").to_owned();
    }
    let (status, _, _) = send(
        &env.lms,
        from_ip(
            "198.51.100.9",
            &host,
            "/v1/auth/refresh",
            None,
            &json!({ "refresh_token": refresh_token }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    // Signup endpoints: one request an hour per address here.
    let signup = |slug: &str| {
        json!({
            "organization": {"name": "Rate School", "slug": slug, "kind": "school",
                             "country_code": "PK", "timezone": "Asia/Karachi", "default_locale": "en",
                             "size_band": "101-500", "contact_phone": "+92-42-1234567"},
            "admin": {"display_name": "Admin", "email": format!("admin@{slug}.edu.pk"), "password": PASSWORD},
            "accept_terms": true,
            "accept_dpa": true
        })
    };
    let (status, body, _) = send(
        &env.platform,
        from_ip(
            "198.51.100.10",
            "localhost",
            "/v1/signup",
            None,
            &signup("rate-one"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (status, _, retry_after) = send(
        &env.platform,
        from_ip(
            "198.51.100.10",
            "localhost",
            "/v1/signup/resend",
            None,
            &json!({"slug": "rate-one", "email": "admin@rate-one.edu.pk"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(retry_after.is_some_and(|secs| secs > 60));
}
