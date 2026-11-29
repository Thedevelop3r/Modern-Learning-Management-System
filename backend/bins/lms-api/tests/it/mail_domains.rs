//! Sending-domain verification for organisation transactional email
//! (PLAN.md §5) against real Postgres: an organisation adds a domain,
//! DKIM/SPF/DMARC each verify independently via a real DNS lookup, and
//! outgoing account emails switch from the platform's own shared address to
//! the organisation's domain only once all three verify. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

async fn mail_domain(env: &TestEnv, host: &str, owner: &str) -> (StatusCode, Value) {
    call(
        &env.lms,
        Method::GET,
        host,
        "/v1/mail-domain",
        Some(owner),
        None,
    )
    .await
}

async fn verify(env: &TestEnv, host: &str, owner: &str) -> (StatusCode, Value) {
    call(
        &env.lms,
        Method::POST,
        host,
        "/v1/mail-domain/verify",
        Some(owner),
        None,
    )
    .await
}

fn record_named<'a>(records: &'a Value, name: &str) -> (&'a str, &'a str) {
    let record = records
        .as_array()
        .expect("dns_records")
        .iter()
        .find(|record| record["name"].as_str().expect("name") == name)
        .unwrap_or_else(|| panic!("no record named {name}"));
    (
        record["name"].as_str().expect("name"),
        record["value"].as_str().expect("value"),
    )
}

/// The DKIM record's own name isn't predictable (it carries a randomly
/// generated selector), so it's the one record found by a suffix that's
/// unique to it rather than an exact name.
fn dkim_record(records: &Value) -> (&str, &str) {
    let record = records
        .as_array()
        .expect("dns_records")
        .iter()
        .find(|record| {
            record["name"]
                .as_str()
                .expect("name")
                .ends_with("._domainkey.hps.edu.pk")
        })
        .expect("a DKIM record");
    (
        record["name"].as_str().expect("name"),
        record["value"].as_str().expect("value"),
    )
}

#[tokio::test]
async fn a_sending_domain_verifies_record_by_record_and_switches_outgoing_mail() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("hps", "owner@hps.edu.pk").await;

    let (status, missing) = mail_domain(&env, &host, &owner).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");

    let (status, added) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/mail-domain",
        Some(&owner),
        Some(json!({ "domain": "HPS.edu.pk." })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["domain"], "hps.edu.pk");
    assert_eq!(added["status"], "pending_verification");
    let (dkim_name, dkim_value) = dkim_record(&added["dns_records"]);
    let dkim_name = dkim_name.to_owned();
    let dkim_value = dkim_value.to_owned();
    let (spf_name, spf_value) = record_named(&added["dns_records"], "hps.edu.pk");
    let spf_name = spf_name.to_owned();
    let spf_value = spf_value.to_owned();
    let (dmarc_name, dmarc_value) = record_named(&added["dns_records"], "_dmarc.hps.edu.pk");
    let dmarc_name = dmarc_name.to_owned();
    let dmarc_value = dmarc_value.to_owned();

    // Adding a second domain is refused while the first is still there.
    let (status, second) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/mail-domain",
        Some(&owner),
        Some(json!({ "domain": "other.edu.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{second}");

    // Nothing published yet: verification fails on the first check (DKIM).
    let (status, unverified) = verify(&env, &host, &owner).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{unverified}");
    assert!(
        unverified["detail"]
            .as_str()
            .expect("detail")
            .contains("DKIM"),
        "{unverified}"
    );

    // Admitting a student before verification emails from the platform's
    // own shared address (the in-memory mailer's default).
    let (status, admitted) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/students",
        Some(&owner),
        Some(json!({
            "first_name": "Ali", "last_name": "Raza", "date_of_birth": "2000-01-01",
            "email": "ali@example.com", "send_credentials": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    assert_eq!(
        env.outbox.last_from("ali@example.com").as_deref(),
        Some("no-reply@modernlms.test")
    );

    // Publish DKIM only: SPF is checked next and still fails.
    env.dns.set(&dkim_name, &[&dkim_value]);
    let (status, still_missing_spf) = verify(&env, &host, &owner).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{still_missing_spf}"
    );
    assert!(
        still_missing_spf["detail"]
            .as_str()
            .expect("detail")
            .contains("SPF"),
        "{still_missing_spf}"
    );

    // Publish SPF: DMARC is checked next and still fails.
    env.dns.set(&spf_name, &[&spf_value]);
    let (status, still_missing_dmarc) = verify(&env, &host, &owner).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{still_missing_dmarc}"
    );
    assert!(
        still_missing_dmarc["detail"]
            .as_str()
            .expect("detail")
            .contains("DMARC"),
        "{still_missing_dmarc}"
    );

    // Publish DMARC: all three now verify.
    env.dns.set(&dmarc_name, &[&dmarc_value]);
    let (status, verified) = verify(&env, &host, &owner).await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert_eq!(verified["status"], "verified");

    // A second admission now emails from the organisation's own domain.
    let (status, admitted2) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/students",
        Some(&owner),
        Some(json!({
            "first_name": "Basit", "last_name": "Khan", "date_of_birth": "2001-02-02",
            "email": "basit@example.com", "send_credentials": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted2}");
    assert_eq!(
        env.outbox.last_from("basit@example.com").as_deref(),
        Some("no-reply@hps.edu.pk")
    );

    // Removing it reverts to the platform's own address.
    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        "/v1/mail-domain",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, gone) = mail_domain(&env, &host, &owner).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{gone}");
}
