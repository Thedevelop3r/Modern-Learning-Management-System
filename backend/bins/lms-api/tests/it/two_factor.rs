//! Two-factor authentication against real Postgres and MinIO: required for
//! administrators, setup and confirmation, two-step sign-in with replay
//! protection, recovery codes, lockout, turning it off and an administrator's
//! reset. Requires Docker.

use crate::common;

use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use mlms_auth::totp::{STEP_SECS, TotpSecret};
use serde_json::{Value, json};
use uuid::Uuid;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs()
}

async fn api(
    env: &TestEnv,
    host: &str,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    call(&env.lms, method, host, uri, token, body).await
}

/// Signs in with the password only; returns the response body.
async fn password_step(env: &TestEnv, host: &str, email: &str) -> Value {
    let (status, body) = api(
        env,
        host,
        Method::POST,
        "/v1/auth/login",
        None,
        Some(json!({ "login": email, "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn second_step(
    env: &TestEnv,
    host: &str,
    challenge: &str,
    code: &str,
) -> (StatusCode, Value) {
    api(
        env,
        host,
        Method::POST,
        "/v1/auth/login/two-factor",
        None,
        Some(json!({ "challenge": challenge, "code": code })),
    )
    .await
}

/// Sets up and confirms an authenticator app; returns its secret and the
/// recovery codes.
async fn enroll(env: &TestEnv, host: &str, token: &str) -> (TotpSecret, Vec<String>) {
    let (status, setup) = api(
        env,
        host,
        Method::POST,
        "/v1/me/two-factor/setup",
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{setup}");
    let secret =
        TotpSecret::from_base32(setup["secret"].as_str().expect("secret")).expect("base32");
    let (status, body) = api(
        env,
        host,
        Method::POST,
        "/v1/me/two-factor/confirm",
        Some(token),
        Some(json!({ "code": secret.code_at(now()) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let codes = body["recovery_codes"]
        .as_array()
        .expect("codes")
        .iter()
        .map(|code| code.as_str().expect("code").to_owned())
        .collect();
    (secret, codes)
}

#[tokio::test]
async fn two_factor_authentication() {
    let env = TestEnv::start_with(|settings| settings.auth.require_admin_two_factor = true).await;
    let (host, owner) = env.organization("tfa", "owner@tfa.edu.pk").await;
    let teacher = env
        .user_with_role(&host, "teacher@tfa.edu.pk", "Teacher", "teacher")
        .await;
    let db = env.tenant_db(&host).await;
    let owner_id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE email = 'owner@tfa.edu.pk'")
            .fetch_one(&db)
            .await
            .expect("owner id");

    // Administrators must turn it on before anything else; others needn't.
    let (_, me) = api(&env, &host, Method::GET, "/v1/me", Some(&owner), None).await;
    assert_eq!(me["two_factor_required"], true);
    assert_eq!(me["two_factor_enabled"], false);
    let (status, body) = api(&env, &host, Method::GET, "/v1/campuses", Some(&owner), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|d| d.contains("two-factor")),
        "{body}"
    );
    let (_, me) = api(&env, &host, Method::GET, "/v1/me", Some(&teacher), None).await;
    assert_eq!(me["two_factor_required"], false);

    // Setup can be repeated until confirmed; a wrong code is refused.
    let (status, setup) = api(
        &env,
        &host,
        Method::POST,
        "/v1/me/two-factor/setup",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let uri = setup["otpauth_uri"].as_str().expect("uri");
    assert!(
        uri.starts_with("otpauth://totp/tfa%20school:owner%40tfa.edu.pk?secret="),
        "{uri}"
    );
    let (status, _) = api(
        &env,
        &host,
        Method::POST,
        "/v1/me/two-factor/confirm",
        Some(&owner),
        Some(json!({ "code": "000000" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (secret, recovery) = enroll(&env, &host, &owner).await;
    assert_eq!(recovery.len(), 10);
    let (status, _) = api(
        &env,
        &host,
        Method::POST,
        "/v1/me/two-factor/setup",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "already on");

    let (status, _) = api(&env, &host, Method::GET, "/v1/campuses", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "enrolled administrators continue");
    let (_, state) = api(
        &env,
        &host,
        Method::GET,
        "/v1/me/two-factor",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(
        state,
        json!({ "enabled": true, "required": false, "recovery_codes_left": 10 })
    );

    // The password alone now returns a challenge, not tokens.
    let first = password_step(&env, &host, "owner@tfa.edu.pk").await;
    assert_eq!(first["two_factor_required"], true);
    assert!(first["access_token"].is_null());
    let challenge = first["challenge"].as_str().expect("challenge").to_owned();

    // A code works once: the step just used is refused, the next one works.
    let step = (now() / STEP_SECS) as i64;
    sqlx::query("UPDATE user_totp SET last_used_step = $2 WHERE user_id = $1")
        .bind(owner_id)
        .bind(step)
        .execute(&db)
        .await
        .expect("mark step used");
    let (status, _) = second_step(&env, &host, &challenge, "123456").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = second_step(
        &env,
        &host,
        &challenge,
        &secret.code_at(step as u64 * STEP_SECS),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "replayed code");
    let next = secret.code_at((step as u64 + 1) * STEP_SECS);
    let (status, tokens) = second_step(&env, &host, &challenge, &next).await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    assert!(tokens["access_token"].is_string());
    let (status, _) = second_step(&env, &host, &challenge, &next).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "challenge used");
    let (status, _) = second_step(&env, &host, "made-up", &next).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Recovery codes work once, however they're typed.
    let challenge = password_step(&env, &host, "owner@tfa.edu.pk").await["challenge"]
        .as_str()
        .expect("challenge")
        .to_owned();
    let typed = format!(" {} ", recovery[0].to_uppercase().replace('-', " - "));
    let (status, body) = second_step(&env, &host, &challenge, &typed).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let challenge = password_step(&env, &host, "owner@tfa.edu.pk").await["challenge"]
        .as_str()
        .expect("challenge")
        .to_owned();
    let (status, _) = second_step(&env, &host, &challenge, &recovery[0]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "spent recovery code");
    let (_, state) = api(
        &env,
        &host,
        Method::GET,
        "/v1/me/two-factor",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(state["recovery_codes_left"], 9);

    // Guessing codes locks the second step, even for a right code.
    for _ in 0..4 {
        let (status, _) = second_step(&env, &host, &challenge, "999999").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _) = second_step(&env, &host, &challenge, &recovery[1]).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    sqlx::query("DELETE FROM login_throttles")
        .execute(&db)
        .await
        .expect("unlock");

    // New recovery codes replace the old ones.
    sqlx::query("UPDATE user_totp SET last_used_step = NULL")
        .execute(&db)
        .await
        .expect("allow code");
    let (status, fresh) = api(
        &env,
        &host,
        Method::POST,
        "/v1/me/two-factor/recovery-codes",
        Some(&owner),
        Some(json!({ "code": secret.code_at(now()) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    assert_eq!(fresh["recovery_codes"].as_array().map(Vec::len), Some(10));
    let (status, _) = second_step(&env, &host, &challenge, &recovery[1]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "old recovery code");
    let fresh_code = fresh["recovery_codes"][0].as_str().expect("code");
    let (status, _) = second_step(&env, &host, &challenge, fresh_code).await;
    assert_eq!(status, StatusCode::OK);

    // Required accounts can't turn it off; others can, with their password.
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        "/v1/me/two-factor",
        Some(&owner),
        Some(json!({ "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    enroll(&env, &host, &teacher).await;
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        "/v1/me/two-factor",
        Some(&teacher),
        Some(json!({ "password": "not my password" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        "/v1/me/two-factor",
        Some(&teacher),
        Some(json!({ "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let body = password_step(&env, &host, "teacher@tfa.edu.pk").await;
    assert!(body["access_token"].is_string(), "password only again");

    // Another administrator resets a lost device.
    let admin = env
        .user_with_role(&host, "admin@tfa.edu.pk", "Second Admin", "owner")
        .await;
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        &format!("/v1/users/{owner_id}/two-factor"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "not enrolled themselves");
    enroll(&env, &host, &admin).await;
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        &format!("/v1/users/{owner_id}/two-factor"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        &format!("/v1/users/{owner_id}/two-factor"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "already off");
    let body = password_step(&env, &host, "owner@tfa.edu.pk").await;
    let owner = body["access_token"].as_str().expect("tokens").to_owned();
    let (status, _) = api(&env, &host, Method::GET, "/v1/campuses", Some(&owner), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "must set it up again");

    let mut actions: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT action FROM audit_log WHERE action LIKE 'user.two_factor%' \
         OR action LIKE 'user.recovery%'",
    )
    .fetch_all(&db)
    .await
    .expect("audit");
    actions.sort();
    assert_eq!(
        actions,
        [
            "user.recovery_code_used",
            "user.recovery_codes_regenerated",
            "user.two_factor_disabled",
            "user.two_factor_enabled",
            "user.two_factor_reset"
        ]
    );
}
