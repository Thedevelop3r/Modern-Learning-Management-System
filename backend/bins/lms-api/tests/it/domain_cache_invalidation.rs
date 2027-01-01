//! A custom domain that fails its periodic ownership re-check (PLAN.md §5)
//! must stop being served everywhere at once, not just in whichever
//! `lms-api` process happens to run the provisioner's check. Before the NATS
//! wiring in `mlms_tenancy::events`, nothing invalidated the registry's
//! cached record at all here — not even in the process that made the
//! change — so every replica (including that one) kept serving a domain
//! whose DNS ownership record had just failed for up to 60s. Requires Docker.

use crate::common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use mlms_tenancy::TenantEvents;
use serde_json::{Value, json};
use std::sync::Arc;

/// A second `lms-api` process against the same control database and NATS,
/// standing in for another replica behind the load balancer.
async fn replica(env: &TestEnv) -> Router {
    let mut state = lms_api::AppState::from_settings(&env.settings).expect("lms state");
    let events = TenantEvents::connect(&env.settings.redis.url)
        .await
        .expect("connect redis (replica)");
    tokio::spawn(
        events
            .clone()
            .subscribe_status_changes(Arc::clone(&state.registry)),
    );
    state.events = Some(events);
    lms_api::app(state, &env.settings.http)
}

async fn served_slug(app: &Router, host: &str) -> Option<String> {
    let (status, body) = call(
        app,
        Method::GET,
        host,
        "/v1/public/tenant-config",
        None,
        None,
    )
    .await;
    (status == StatusCode::OK).then(|| body["slug"].as_str().expect("slug").to_owned())
}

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

/// Marks every domain as due for its periodic check.
async fn make_due(env: &TestEnv) {
    sqlx::query("UPDATE domains SET last_checked_at = now() - interval '1 day'")
        .execute(&env.control)
        .await
        .expect("age checks");
}

/// Polls `attempt` until it returns `expected` or the budget runs out — NATS
/// delivery and the subscriber's own processing are async.
async fn eventually(expected: Option<String>, mut attempt: impl AsyncFnMut() -> Option<String>) {
    for _ in 0..50 {
        if attempt().await == expected {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("did not reach {expected:?} within the time budget");
}

#[tokio::test]
async fn a_domain_disabled_by_the_provisioner_stops_being_served_on_every_replica_at_once() {
    let env = TestEnv::start_with(|settings| {
        settings.domains.max_failed_checks = 1;
    })
    .await;
    let (host, owner) = env.organization("hps", "owner@hps.edu.pk").await;
    let record = "_modernlms-verify.lms.hps.edu.pk";

    let (status, domain) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains",
        &owner,
        Some(json!({ "hostname": "lms.hps.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{domain}");
    let token = domain["dns_records"][0]["value"]
        .as_str()
        .expect("token")
        .to_owned();
    env.dns.set(record, &[&token]);
    let (status, domain) = api(
        &env,
        &host,
        Method::POST,
        "/v1/domains/lms.hps.edu.pk/verify",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{domain}");

    // A second lms-api process — another replica — also serves this domain
    // and has its own cached record of it, entirely independent of env.lms.
    let replica = replica(&env).await;
    assert_eq!(
        served_slug(&env.lms, "lms.hps.edu.pk").await.as_deref(),
        Some("hps")
    );
    assert_eq!(
        served_slug(&replica, "lms.hps.edu.pk").await.as_deref(),
        Some("hps"),
        "sanity check: the replica's own cache is warm before the DNS record breaks"
    );

    // The ownership record disappears; the provisioner's next re-check
    // disables the domain after a single failure (max_failed_checks = 1).
    env.dns.remove(record);
    make_due(&env).await;
    let report = env.provisioner.recheck_domains().await.expect("recheck");
    assert_eq!((report.checked, report.disabled), (1, 1));

    // Every replica — including the one that ran the check, and the
    // independent second one — stops serving it well under the 60s TTL.
    eventually(None, || served_slug(&env.lms, "lms.hps.edu.pk")).await;
    eventually(None, || served_slug(&replica, "lms.hps.edu.pk")).await;
}
