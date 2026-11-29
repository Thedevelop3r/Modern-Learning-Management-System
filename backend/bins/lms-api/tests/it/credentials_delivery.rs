//! Emailing sign-in details against real Postgres and MinIO: new staff,
//! password resets, admitted students and their guardians, only when asked
//! and only to accounts with an address; links use the primary custom domain
//! once there is one. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

#[tokio::test]
async fn sign_in_details_are_emailed_when_asked() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("cred", "owner@cred.edu.pk").await;
    let api = |method: Method, uri: &str, body: Option<Value>| {
        let (host, owner, uri) = (host.clone(), owner.clone(), uri.to_owned());
        let lms = env.lms.clone();
        async move { call(&lms, method, &host, &uri, Some(&owner), body).await }
    };
    let sent_before = env.outbox.messages().len();

    // Without asking, nothing is sent.
    let (status, quiet) = api(
        Method::POST,
        "/v1/staff",
        Some(json!({ "first_name": "Bina", "last_name": "Shah", "email": "bina@cred.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quiet}");
    assert_eq!(quiet["credentials_sent"], false);
    assert_eq!(env.outbox.messages().len(), sent_before);

    // New staff: the address, username and temporary password.
    let (status, staff) = api(
        Method::POST,
        "/v1/staff",
        Some(json!({
            "first_name": "Ali", "last_name": "Raza", "email": "ali@cred.edu.pk",
            "send_credentials": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{staff}");
    assert_eq!(staff["credentials_sent"], true);
    let email = env.outbox.last_to("ali@cred.edu.pk").expect("staff email");
    assert_eq!(email.subject, "Your cred school account");
    assert!(
        email
            .text
            .contains("Sign in at https://cred.modernlms.test with:"),
        "{}",
        email.text
    );
    let username = staff["staff"]["username"].as_str().expect("username");
    assert!(email.text.contains(&format!("Username: {username}\n")));
    let password = staff["temporary_password"].as_str().expect("password");
    assert!(
        email
            .text
            .contains(&format!("Temporary password: {password}\n"))
    );

    // A reset sends the new password, which signs in.
    let staff_id = staff["staff"]["user_id"].as_str().expect("id");
    let (status, reset) = api(
        Method::POST,
        &format!("/v1/users/{staff_id}/reset-password?send_credentials=true"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    assert_eq!(reset["credentials_sent"], true);
    let email = env.outbox.last_to("ali@cred.edu.pk").expect("reset email");
    assert_eq!(email.subject, "Your cred school password was reset");
    let new_password = reset["temporary_password"].as_str().expect("password");
    assert!(email.text.contains(new_password));
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({ "login": username, "password": new_password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A student without an address gets nothing; their new guardian does.
    let (status, admitted) = api(
        Method::POST,
        "/v1/students",
        Some(json!({
            "first_name": "Zoya", "last_name": "Khan",
            "guardians": [{
                "first_name": "Hina", "last_name": "Khan", "email": "hina@parents.pk",
                "relationship": "mother", "consent_recorded": true
            }],
            "send_credentials": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    assert_eq!(admitted["credentials_sent"], false);
    let guardian = &admitted["new_guardians"][0];
    assert_eq!(guardian["credentials_sent"], true);
    let email = env
        .outbox
        .last_to("hina@parents.pk")
        .expect("guardian email");
    assert!(
        email
            .text
            .contains(guardian["temporary_password"].as_str().expect("password"))
    );

    // Once there is a primary custom domain, links use it.
    let record = env
        .state
        .registry
        .resolve_host(&host)
        .await
        .expect("resolve")
        .expect("tenant");
    sqlx::query(
        "INSERT INTO domains (hostname, tenant_id, is_primary, status, verification_token) \
         VALUES ('lms.cred.edu.pk', $1, true, 'active', 'mlms-test')",
    )
    .bind(record.context.tenant_id.as_uuid())
    .execute(&env.control)
    .await
    .expect("primary domain");

    let student_id = admitted["student"]["user_id"].as_str().expect("student");
    let (status, linked) = api(
        Method::POST,
        &format!("/v1/students/{student_id}/guardians?send_credentials=true"),
        Some(json!({
            "first_name": "Omar", "last_name": "Khan", "email": "omar@parents.pk",
            "relationship": "father"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{linked}");
    assert_eq!(linked["credentials_sent"], true);
    let email = env
        .outbox
        .last_to("omar@parents.pk")
        .expect("linked guardian email");
    assert!(
        email
            .text
            .contains("Sign in at https://lms.cred.edu.pk with:"),
        "{}",
        email.text
    );
}
