//! Custom domains against real Postgres and MinIO: adding a hostname,
//! TXT ownership verification, serving and signing in on the domain, the
//! edge's certificate check, claims across organisations, the primary
//! domain, periodic re-checks that stop and restore serving, and removal.
//! Requires Docker.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use common::{TestEnv, call, send};
use serde_json::{Value, json};

async fn api(
    env: &TestEnv,
    host: &str,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    call(&env.lms, method, host, uri, Some(token), body).await
}

async fn edge_allows(env: &TestEnv, host: &str) -> StatusCode {
    let (status, _) = send(
        &env.platform,
        Request::get(format!("/internal/domains/allowed?host={host}"))
            .header("x-internal-token", &env.settings.domains.internal_token)
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    status
}

#[tokio::test]
async fn edge_ask_requires_the_internal_token() {
    let env = TestEnv::start().await;
    let (host, _) = env.organization("gpstok", "owner@gpstok.edu.pk").await;
    let (status, _) = send(
        &env.platform,
        Request::get(format!("/internal/domains/allowed?host={host}"))
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &env.platform,
        Request::get(format!("/internal/domains/allowed?host={host}"))
            .header("x-internal-token", "wrong")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

async fn served_slug(env: &TestEnv, host: &str) -> Option<String> {
    let (status, body) = call(
        &env.lms,
        Method::GET,
        host,
        "/v1/public/tenant-config",
        None,
        None,
    )
    .await;
    (status == StatusCode::OK).then(|| body["slug"].as_str().expect("slug").to_owned())
}

/// Marks every domain as due for its periodic check.
async fn make_due(env: &TestEnv) {
    sqlx::query("UPDATE domains SET last_checked_at = now() - interval '1 day'")
        .execute(&env.control)
        .await
        .expect("age checks");
}

#[tokio::test]
async fn custom_domains_are_verified_served_and_rechecked() {
    let env = TestEnv::start_with(|settings| {
        settings.domains.max_per_organization = 3;
        settings.domains.max_failed_checks = 2;
    })
    .await;
    let (host, owner) = env.organization("hps", "owner@hps.edu.pk").await;
    let (city_host, city_owner) = env.organization("city", "owner@city.edu.pk").await;
    let teacher = env
        .user_with_role(&host, "teacher@hps.edu.pk", "Teacher", "teacher")
        .await;
    let lms_record = "_modernlms-verify.lms.hps.edu.pk";

    // Adding returns the records to create.
    let (status, domain) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains",
        &owner,
        Some(json!({ "hostname": " LMS.HPS.edu.pk. " })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{domain}");
    assert_eq!(domain["hostname"], "lms.hps.edu.pk");
    assert_eq!(domain["status"], "pending_verification");
    assert_eq!(domain["is_primary"], false);
    let records = domain["dns_records"].as_array().expect("records");
    assert_eq!(records[0]["type"], "TXT");
    assert_eq!(records[0]["name"], lms_record);
    let token = records[0]["value"].as_str().expect("token").to_owned();
    assert!(token.starts_with("mlms-"));
    assert_eq!(records[1]["type"], "CNAME");
    assert_eq!(records[1]["name"], "lms.hps.edu.pk");
    assert_eq!(
        records[1]["value"],
        env.settings.domains.cname_target.as_str()
    );

    for bad in [
        "localhost",
        "hps.modernlms.test",
        "127.0.0.1",
        "https://lms.hps.edu.pk",
        "lms.hps.edu.pk/login",
    ] {
        let (status, body) = api(
            &env,
            &host,
            Method::POST,
            "/v1/domains",
            &owner,
            Some(json!({ "hostname": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}: {body}");
    }
    let (status, _) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains",
        &owner,
        Some(json!({ "hostname": "lms.hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Only organisation settings managers see or change domains.
    let (status, _) = api(&env, &host, Method::GET, "/v1/domains", &teacher, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains",
        &teacher,
        Some(json!({ "hostname": "x.hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Unverified: not served, no certificate.
    assert_eq!(served_slug(&env, "lms.hps.edu.pk").await, None);
    assert_eq!(
        edge_allows(&env, "lms.hps.edu.pk").await,
        StatusCode::NOT_FOUND
    );

    // A missing or wrong record is explained and remembered.
    let verify = "/v1/domains/lms.hps.edu.pk/verify";
    let (status, body) = api(&env, &host, Method::POST, verify, &owner, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|d| d.contains(lms_record)),
        "{body}"
    );
    env.dns.set(lms_record, &["some-other-verification=1"]);
    let (status, body) = api(&env, &host, Method::POST, verify, &owner, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["detail"]
            .as_str()
            .is_some_and(|d| d.contains("does not contain")),
        "{body}"
    );
    let (_, list) = api(&env, &host, Method::GET, "/v1/domains", &owner, None).await;
    assert!(list[0]["check_error"].is_string());
    assert!(list[0]["last_checked_at"].is_string());

    // The right record: served on the domain, sign-in works there, and the
    // edge may issue a certificate.
    env.dns
        .set(lms_record, &["some-other-verification=1", &token]);
    let (status, domain) = api(&env, &host, Method::POST, verify, &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{domain}");
    assert_eq!(domain["status"], "active");
    assert!(domain["verified_at"].is_string());
    assert!(domain["check_error"].is_null());
    assert_eq!(
        served_slug(&env, "lms.hps.edu.pk").await.as_deref(),
        Some("hps")
    );
    env.login("lms.hps.edu.pk", "owner@hps.edu.pk").await;
    assert_eq!(
        edge_allows(&env, "LMS.hps.edu.pk:443").await,
        StatusCode::OK
    );
    assert_eq!(
        edge_allows(&env, "hps.modernlms.test").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        edge_allows(&env, "nope.example.com").await,
        StatusCode::NOT_FOUND
    );

    // A verified domain can't be claimed elsewhere; an unverified claim can.
    let (status, _) = api(
        &env,
        &city_host,
        Method::POST,
        "/v1/domains",
        &city_owner,
        Some(json!({ "hostname": "lms.hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = api(
        &env,
        &city_host,
        Method::POST,
        "/v1/domains",
        &city_owner,
        Some(json!({ "hostname": "portal.hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains",
        &owner,
        Some(json!({ "hostname": "portal.hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, city_list) = api(
        &env,
        &city_host,
        Method::GET,
        "/v1/domains",
        &city_owner,
        None,
    )
    .await;
    assert_eq!(city_list, json!([]));

    // Primary: only active domains, and only one at a time.
    let (status, _) = api(
        &env,
        &host,
        Method::PATCH,
        "/v1/domains/portal.hps.edu.pk",
        &owner,
        Some(json!({ "is_primary": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, body) = api(
        &env,
        &host,
        Method::PATCH,
        "/v1/domains/lms.hps.edu.pk",
        &owner,
        Some(json!({ "is_primary": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["is_primary"], true);

    let (status, apex) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains",
        &owner,
        Some(json!({ "hostname": "hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let apex_token = apex["dns_records"][0]["value"].as_str().expect("token");
    env.dns.set("_modernlms-verify.hps.edu.pk", &[apex_token]);
    let (status, _) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains/hps.edu.pk/verify",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = api(
        &env,
        &host,
        Method::PATCH,
        "/v1/domains/hps.edu.pk",
        &owner,
        Some(json!({ "is_primary": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = api(&env, &host, Method::GET, "/v1/domains", &owner, None).await;
    let primaries: Vec<&str> = list
        .as_array()
        .expect("list")
        .iter()
        .filter(|d| d["is_primary"] == true)
        .map(|d| d["hostname"].as_str().expect("hostname"))
        .collect();
    assert_eq!(primaries, ["hps.edu.pk"]);
    let (_, config) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/public/tenant-config",
        None,
        None,
    )
    .await;
    assert_eq!(config["primary_domain"], "hps.edu.pk");
    let (_, config) = call(
        &env.lms,
        Method::GET,
        &city_host,
        "/v1/public/tenant-config",
        None,
        None,
    )
    .await;
    assert!(config["primary_domain"].is_null());
    assert_eq!(list[0]["hostname"], "hps.edu.pk", "primary listed first");

    // The limit here is three domains.
    let (status, body) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains",
        &owner,
        Some(json!({ "hostname": "www.hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // Periodic re-checks: a record that disappears stops the domain being
    // served after two failed checks; pending domains aren't checked.
    env.dns.remove(lms_record);
    make_due(&env).await;
    let report = env.provisioner.recheck_domains().await.expect("recheck");
    assert_eq!(
        (report.checked, report.disabled, report.restored),
        (2, 0, 0)
    );
    assert_eq!(edge_allows(&env, "lms.hps.edu.pk").await, StatusCode::OK);
    let report = env.provisioner.recheck_domains().await.expect("recheck");
    assert_eq!(report.checked, 0, "not due yet");
    make_due(&env).await;
    let report = env.provisioner.recheck_domains().await.expect("recheck");
    assert_eq!(
        (report.checked, report.disabled, report.restored),
        (2, 1, 0)
    );
    assert_eq!(
        edge_allows(&env, "lms.hps.edu.pk").await,
        StatusCode::NOT_FOUND
    );
    let (_, lms) = api(&env, &host, Method::GET, "/v1/domains", &owner, None).await;
    let lms = lms
        .as_array()
        .expect("list")
        .iter()
        .find(|d| d["hostname"] == "lms.hps.edu.pk")
        .expect("lms domain")
        .clone();
    assert_eq!(lms["status"], "misconfigured");
    assert!(lms["check_error"].is_string());

    // The record comes back: served again.
    env.dns.set(lms_record, &[&token]);
    make_due(&env).await;
    let report = env.provisioner.recheck_domains().await.expect("recheck");
    assert_eq!(
        (report.checked, report.disabled, report.restored),
        (2, 0, 1)
    );
    assert_eq!(edge_allows(&env, "lms.hps.edu.pk").await, StatusCode::OK);

    // Removing a domain stops serving it at once.
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        "/v1/domains/lms.hps.edu.pk",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(served_slug(&env, "lms.hps.edu.pk").await, None);
    assert_eq!(
        edge_allows(&env, "lms.hps.edu.pk").await,
        StatusCode::NOT_FOUND
    );
    let (status, _) = api(
        &env,
        &host,
        Method::DELETE,
        "/v1/domains/lms.hps.edu.pk",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api(
        &env,
        &city_host,
        Method::DELETE,
        "/v1/domains/hps.edu.pk",
        &city_owner,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another organisation's domain"
    );

    let db = env.tenant_db(&host).await;
    let mut actions: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT action FROM audit_log WHERE target_type = 'domain'")
            .fetch_all(&db)
            .await
            .expect("audit");
    actions.sort();
    assert_eq!(
        actions,
        [
            "domain.added",
            "domain.primary_changed",
            "domain.removed",
            "domain.verified"
        ]
    );
}
