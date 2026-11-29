//! Signup email verification against real Postgres and MinIO: nothing is
//! provisioned until the admin follows the emailed link; links are single-use,
//! replaced by resends (throttled and capped) and expire, releasing the
//! address. Requires Docker.

use crate::common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{PLATFORM_DOMAIN, TestEnv, call, send, verification_token};
use serde_json::{Value, json};

fn signup(slug: &str, email: &str) -> Value {
    json!({
        "organization": {
            "name": format!("{slug} academy"),
            "slug": slug,
            "kind": "school",
            "country_code": "PK",
            "timezone": "Asia/Karachi",
            "default_locale": "en",
            "size_band": "101-500",
            "contact_phone": "+92-42-1234567"
        },
        "admin": { "display_name": "Hina Malik", "email": email, "password": common::PASSWORD },
        "accept_terms": true,
        "accept_dpa": true
    })
}

async fn status_of(env: &TestEnv, slug: &str) -> (StatusCode, Value) {
    send(
        &env.platform,
        Request::get(format!("/v1/organizations/{slug}/status"))
            .body(Body::empty())
            .expect("request"),
    )
    .await
}

#[tokio::test]
async fn signup_waits_for_email_verification() {
    let env = TestEnv::start().await;
    let email = "hina@nova.edu.pk";

    // Signup sends one link and provisions nothing.
    let (status, body) = env
        .platform_post("/v1/signup", signup("nova", " Hina@Nova.edu.pk "))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body["status"], "pending_verification");
    let messages = env.outbox.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].to, email);
    assert!(messages[0].subject.contains("nova academy"));
    assert!(messages[0].text.contains("https://nova.modernlms.test"));
    let first_token = verification_token(&env.outbox, email);

    let (_, body) = status_of(&env, "nova").await;
    assert_eq!(body["status"], "pending_verification");
    assert!(!env.provisioner.run_once().await.expect("idle"));
    let host = format!("nova.{PLATFORM_DOMAIN}");
    let (status, _) = call(
        &env.lms,
        axum::http::Method::GET,
        &host,
        "/v1/public/tenant-config",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The address stays taken while the link is valid.
    let (status, _) = env
        .platform_post("/v1/signup", signup("nova", "someone@else.com"))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Garbage and empty tokens are refused.
    for token in ["", "not-a-token", &"x".repeat(500)] {
        let (status, body) = env
            .platform_post("/v1/signup/verify", json!({ "token": token }))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    // Resending straight away is throttled; the answer never says so.
    let resend = json!({ "slug": "nova", "email": email });
    let (status, _) = env.platform_post("/v1/signup/resend", resend.clone()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(env.outbox.messages().len(), 1);

    // Wrong email or unknown slug: same answer, nothing sent.
    for other in [
        json!({ "slug": "nova", "email": "intruder@nova.edu.pk" }),
        json!({ "slug": "nowhere", "email": email }),
    ] {
        sqlx::query("UPDATE signup_verifications SET last_sent_at = now() - interval '1 hour'")
            .execute(&env.control)
            .await
            .expect("age last send");
        let (status, _) = env.platform_post("/v1/signup/resend", other).await;
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    assert_eq!(env.outbox.messages().len(), 1);

    // After the interval, a resend replaces the link.
    let (status, _) = env
        .platform_post(
            "/v1/signup/resend",
            json!({ "slug": " NOVA ", "email": "HINA@nova.edu.pk" }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(env.outbox.messages().len(), 2);
    let second_token = verification_token(&env.outbox, email);
    assert_ne!(first_token, second_token);
    let (status, _) = env
        .platform_post("/v1/signup/verify", json!({ "token": first_token }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "replaced link");

    // Sends are capped per signup.
    sqlx::query(
        "UPDATE signup_verifications SET send_count = $1, last_sent_at = now() - interval '1 hour'",
    )
    .bind(env.settings.signup.max_sends)
    .execute(&env.control)
    .await
    .expect("reach cap");
    env.platform_post("/v1/signup/resend", resend.clone()).await;
    assert_eq!(env.outbox.messages().len(), 2);

    // Verifying queues provisioning once; the link can't be used again.
    let (status, body) = env
        .platform_post("/v1/signup/verify", json!({ "token": second_token }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "provisioning");
    assert_eq!(body["slug"], "nova");
    assert_eq!(body["url"], "https://nova.modernlms.test");
    let (status, _) = env
        .platform_post("/v1/signup/verify", json!({ "token": second_token }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM signup_verifications")
        .fetch_one(&env.control)
        .await
        .expect("count");
    assert_eq!(
        remaining, 0,
        "the password hash leaves the verification table"
    );

    // Resending after verification sends nothing.
    env.platform_post("/v1/signup/resend", resend).await;
    assert_eq!(env.outbox.messages().len(), 2);

    assert!(env.provisioner.run_once().await.expect("provision"));
    assert!(!env.provisioner.run_once().await.expect("single job"));
    let (_, body) = status_of(&env, "nova").await;
    assert_eq!(body["status"], "active");
    env.login(&host, email).await;

    // An expired link can't be used, and its address is released to a new signup.
    let (status, _) = env
        .platform_post("/v1/signup", signup("orbit", "first@orbit.edu.pk"))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let expired_token = verification_token(&env.outbox, "first@orbit.edu.pk");
    sqlx::query("UPDATE signup_verifications SET expires_at = now() - interval '1 second'")
        .execute(&env.control)
        .await
        .expect("expire");
    let (status, _) = env
        .platform_post("/v1/signup/verify", json!({ "token": expired_token }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = env
        .platform_post("/v1/signup", signup("orbit", "second@orbit.edu.pk"))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (status, body) = env
        .platform_post(
            "/v1/signup/verify",
            json!({ "token": verification_token(&env.outbox, "second@orbit.edu.pk") }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The provisioner removes signups whose links expired, and only those.
    let (status, _) = env
        .platform_post("/v1/signup", signup("stale", "stale@stale.edu.pk"))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let (status, _) = env
        .platform_post("/v1/signup", signup("fresh", "fresh@fresh.edu.pk"))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    sqlx::query(
        "UPDATE signup_verifications v SET expires_at = now() - interval '1 second' \
         FROM organizations o WHERE o.id = v.tenant_id AND o.slug = 'stale'",
    )
    .execute(&env.control)
    .await
    .expect("expire stale");
    assert_eq!(
        env.provisioner
            .purge_expired_signups()
            .await
            .expect("purge"),
        1
    );
    let (status, _) = status_of(&env, "stale").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, body) = status_of(&env, "fresh").await;
    assert_eq!(body["status"], "pending_verification");
    let (_, body) = status_of(&env, "orbit").await;
    assert_eq!(body["status"], "provisioning");
}

async fn slug_availability(env: &TestEnv, slug: &str) -> Value {
    let (status, body) = send(
        &env.platform,
        Request::get(format!("/v1/signup/slug-availability?slug={slug}"))
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn slug_availability_follows_the_signup_rules() {
    let env = TestEnv::start().await;

    let free = slug_availability(&env, "%20Fresh-School%20").await;
    assert_eq!(free["slug"], "fresh-school");
    assert_eq!(free["available"], true, "{free}");
    assert!(free["reason"].is_null());

    for invalid in ["ab", "-bad", "www", "has_underscore"] {
        let body = slug_availability(&env, invalid).await;
        assert_eq!(body["available"], false, "{invalid}: {body}");
        assert!(body["reason"].is_string(), "{invalid}: {body}");
    }

    // An unverified signup still holds its address until the link expires.
    let (status, body) = env
        .platform_post("/v1/signup", signup("fresh-school", "hina@fresh.edu.pk"))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let held = slug_availability(&env, "fresh-school").await;
    assert_eq!(held["available"], false, "{held}");
    assert_eq!(held["reason"], "This organisation address is already taken");

    sqlx::query("UPDATE signup_verifications SET expires_at = now() - interval '1 second'")
        .execute(&env.control)
        .await
        .expect("expire link");
    let released = slug_availability(&env, "fresh-school").await;
    assert_eq!(released["available"], true, "{released}");
}
