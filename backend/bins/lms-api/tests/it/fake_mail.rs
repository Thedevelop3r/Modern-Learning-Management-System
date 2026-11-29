//! Development fake inboxes end to end (docs/plans/0001-signup-admissions-mail.md
//! §3.2), against a real database: made-up inboxes, mail routed into them
//! instead of SMTP, every inbox operation, an organisation signing up with
//! one, and fake mail being entirely absent when it's turned off.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, PLATFORM_DOMAIN, TestEnv, send};
use serde_json::{Value, json};

async fn fake(
    env: &TestEnv,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("request");
    send(&env.platform, request).await
}

/// Creates an inbox and signs in to it: (address, password, token).
async fn inbox(env: &TestEnv, name: &str) -> (String, String, String) {
    let (status, created) = fake(
        env,
        Method::POST,
        "/v1/fake-mail/mailboxes",
        None,
        Some(json!({ "display_name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let address = created["address"].as_str().expect("address").to_owned();
    let password = created["password"].as_str().expect("password").to_owned();
    let token = sign_in(env, &address, &password).await;
    (address, password, token)
}

async fn sign_in(env: &TestEnv, address: &str, password: &str) -> String {
    let (status, session) = fake(
        env,
        Method::POST,
        "/v1/fake-mail/auth/login",
        None,
        Some(json!({ "address": address, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    session["access_token"].as_str().expect("token").to_owned()
}

async fn folder(env: &TestEnv, token: &str, query: &str) -> Vec<Value> {
    let (status, body) = fake(
        env,
        Method::GET,
        &format!("/v1/fake-mail/messages?{query}"),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array().expect("array").clone()
}

async fn unread(env: &TestEnv, token: &str) -> i64 {
    let (status, me) = fake(env, Method::GET, "/v1/fake-mail/me", Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    me["unread"].as_i64().expect("unread")
}

#[tokio::test]
async fn fake_inboxes_receive_and_manage_mail() {
    let env = TestEnv::start().await;
    let (status, availability) = fake(&env, Method::GET, "/v1/fake-mail/status", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        availability,
        json!({ "enabled": true, "domain": "fakemail.localhost" })
    );
    let (ayesha, ayesha_password, ayesha_token) = inbox(&env, "Ayesha Malik").await;
    let (omar, _, omar_token) = inbox(&env, "Omar").await;

    assert!(ayesha.starts_with("ayesha.malik."), "{ayesha}");
    assert!(ayesha.ends_with("@fakemail.localhost"), "{ayesha}");
    assert_eq!(ayesha_password.len(), 14);
    assert_ne!(ayesha, omar);

    // Wrong passwords, unknown inboxes and garbage tokens get nowhere.
    for (address, password) in [
        (ayesha.as_str(), "wrong-password-1"),
        ("nobody.abcd@fakemail.localhost", ayesha_password.as_str()),
    ] {
        let (status, _) = fake(
            &env,
            Method::POST,
            "/v1/fake-mail/auth/login",
            None,
            Some(json!({ "address": address, "password": password })),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _) = fake(&env, Method::GET, "/v1/fake-mail/me", Some("garbage"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = fake(&env, Method::GET, "/v1/fake-mail/messages", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Addresses are case-insensitive at sign-in.
    sign_in(&env, &ayesha.to_uppercase(), &ayesha_password).await;
    assert_eq!(unread(&env, &ayesha_token).await, 0);

    // Ayesha writes to Omar, to herself, to an inbox that doesn't exist and
    // to an outside address: fake ones are stored, the outside one goes to
    // the mailer's own transport, the missing one bounces.
    let (status, sent) = fake(
        &env,
        Method::POST,
        "/v1/fake-mail/messages",
        Some(&ayesha_token),
        Some(json!({
            "to": [omar, ayesha.to_uppercase(), "nobody.zzzz@fakemail.localhost", "someone@example.com", omar],
            "subject": "  Physics notes ",
            "body": "Chapter 3,\nsee you tomorrow."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sent}");
    let deliveries = sent["deliveries"].as_array().expect("deliveries");
    assert_eq!(deliveries.len(), 4, "duplicates collapse: {sent}");
    let delivered = |to: &str| {
        deliveries
            .iter()
            .find(|d| d["to"] == to)
            .map(|d| d["delivered"] == true)
            .expect("delivery")
    };
    assert!(delivered(&omar));
    assert!(delivered(&ayesha));
    assert!(delivered("someone@example.com"));
    assert!(!delivered("nobody.zzzz@fakemail.localhost"));
    assert!(env.outbox.last_to("someone@example.com").is_some());
    assert!(
        env.outbox.last_to(&omar).is_none(),
        "fake mail never reaches SMTP"
    );

    let omar_inbox = folder(&env, &omar_token, "folder=inbox").await;
    assert_eq!(omar_inbox.len(), 1);
    let message = &omar_inbox[0];
    assert_eq!(message["subject"], "Physics notes");
    assert_eq!(message["from_address"], ayesha.as_str());
    assert_eq!(message["from_name"], "Ayesha Malik");
    assert_eq!(message["snippet"], "Chapter 3, see you tomorrow.");
    assert_eq!(message["read"], false);
    assert_eq!(unread(&env, &omar_token).await, 1);
    let ayesha_sent = folder(&env, &ayesha_token, "folder=sent").await;
    assert_eq!(ayesha_sent.len(), 1);
    assert_eq!(ayesha_sent[0]["read"], true);
    assert_eq!(folder(&env, &ayesha_token, "folder=inbox").await.len(), 1);

    // Opening marks read; it can be marked unread again.
    let id = message["id"].as_str().expect("id").to_owned();
    let uri = format!("/v1/fake-mail/messages/{id}");
    let (status, opened) = fake(&env, Method::GET, &uri, Some(&omar_token), None).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["body"], "Chapter 3,\nsee you tomorrow.");
    assert_eq!(opened["read"], true);
    assert_eq!(unread(&env, &omar_token).await, 0);
    let (status, patched) = fake(
        &env,
        Method::PATCH,
        &uri,
        Some(&omar_token),
        Some(json!({ "read": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(unread(&env, &omar_token).await, 1);
    assert_eq!(folder(&env, &omar_token, "unread=true").await.len(), 1);

    // Nobody else can see, change or delete it.
    let (status, _) = fake(&env, Method::GET, &uri, Some(&ayesha_token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = fake(&env, Method::DELETE, &uri, Some(&ayesha_token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Reply, keeping the thread in Omar's own mailbox.
    let (status, reply) = fake(
        &env,
        Method::POST,
        "/v1/fake-mail/messages",
        Some(&omar_token),
        Some(json!({ "to": [ayesha], "subject": "Re: Physics notes", "body": "Thanks!", "in_reply_to": id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reply}");
    let reply_id = reply["id"].as_str().expect("id");
    let (_, reply_copy) = fake(
        &env,
        Method::GET,
        &format!("/v1/fake-mail/messages/{reply_id}"),
        Some(&omar_token),
        None,
    )
    .await;
    assert_eq!(reply_copy["in_reply_to"], id.as_str());
    assert_eq!(folder(&env, &ayesha_token, "q=thanks").await.len(), 1);
    assert_eq!(
        folder(&env, &ayesha_token, "q=nothing-like-this")
            .await
            .len(),
        0
    );

    // Trash, restore, trash again, delete forever, empty the trash.
    let trash = |token: String, id: String| {
        let env = &env;
        async move {
            let (status, body) = fake(
                env,
                Method::PATCH,
                &format!("/v1/fake-mail/messages/{id}"),
                Some(&token),
                Some(json!({ "folder": "trash" })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["folder"], "trash");
        }
    };
    trash(omar_token.clone(), id.clone()).await;
    assert!(folder(&env, &omar_token, "folder=inbox").await.is_empty());
    assert_eq!(folder(&env, &omar_token, "folder=trash").await.len(), 1);
    let (_, restored) = fake(
        &env,
        Method::PATCH,
        &uri,
        Some(&omar_token),
        Some(json!({ "folder": "inbox" })),
    )
    .await;
    assert_eq!(restored["folder"], "inbox");
    trash(omar_token.clone(), id.clone()).await;
    trash(omar_token.clone(), reply_id.to_owned()).await;
    let (status, _) = fake(&env, Method::DELETE, &uri, Some(&omar_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = fake(&env, Method::DELETE, &uri, Some(&omar_token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, emptied) = fake(
        &env,
        Method::DELETE,
        "/v1/fake-mail/trash",
        Some(&omar_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{emptied}");
    assert_eq!(emptied["deleted"], 1);
    assert!(folder(&env, &omar_token, "folder=trash").await.is_empty());
    assert!(folder(&env, &omar_token, "folder=sent").await.is_empty());

    // Bad sends are refused before anything is stored.
    for body in [
        json!({ "to": [], "subject": "x", "body": "x" }),
        json!({ "to": ["not an address"], "subject": "x", "body": "x" }),
        json!({ "to": [omar], "subject": "x".repeat(201), "body": "x" }),
    ] {
        let (status, _) = fake(
            &env,
            Method::POST,
            "/v1/fake-mail/messages",
            Some(&ayesha_token),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(folder(&env, &ayesha_token, "folder=sent").await.len(), 1);
}

#[tokio::test]
async fn an_organisation_can_sign_up_with_a_fake_inbox() {
    let env = TestEnv::start().await;
    let (status, signup) = env
        .platform_post(
            "/v1/signup",
            json!({
                "organization": {
                    "name": "Fake Inbox Academy", "slug": "fia", "kind": "school",
                    "country_code": "PK", "timezone": "Asia/Karachi", "default_locale": "en",
                    "size_band": "1-100", "contact_phone": "+92-42-1234567"
                },
                "admin": { "display_name": "Hina Malik", "use_fake_email": true, "password": PASSWORD },
                "accept_terms": true,
                "accept_dpa": true
            }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{signup}");
    let address = signup["fake_mailbox"]["address"]
        .as_str()
        .expect("fake address")
        .to_owned();
    let password = signup["fake_mailbox"]["password"]
        .as_str()
        .expect("password");
    assert!(address.starts_with("hina.malik."), "{address}");

    // The verification link went to the fake inbox, not SMTP.
    assert!(env.outbox.last_to(&address).is_none());
    let token = sign_in(&env, &address, password).await;
    let inbox = folder(&env, &token, "folder=inbox").await;
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    assert_eq!(
        inbox[0]["subject"],
        "Confirm your email to create Fake Inbox Academy"
    );
    let id = inbox[0]["id"].as_str().expect("id");
    let (_, message) = fake(
        &env,
        Method::GET,
        &format!("/v1/fake-mail/messages/{id}"),
        Some(&token),
        None,
    )
    .await;
    let body = message["body"].as_str().expect("body");
    let verify_token = body
        .split("token=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("token in the link");

    let (status, verified) = env
        .platform_post("/v1/signup/verify", json!({ "token": verify_token }))
        .await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert!(verified.get("fake_mailbox").is_none(), "{verified}");
    assert!(env.provisioner.run_once().await.expect("provision"));

    // The administrator signs in to the workspace with the fake address and
    // the password they chose (not the inbox's).
    let host = format!("fia.{PLATFORM_DOMAIN}");
    env.login(&host, &address).await;

    // Without `use_fake_email`, an empty address is still refused.
    let (status, again) = env
        .platform_post(
            "/v1/signup",
            json!({
                "organization": {
                    "name": "Another", "slug": "another-one", "kind": "school",
                    "country_code": "PK", "timezone": "Asia/Karachi", "default_locale": "en",
                    "size_band": "1-100", "contact_phone": "+92-42-1234567"
                },
                "admin": { "display_name": "Hina Malik", "email": "", "password": PASSWORD },
                "accept_terms": true,
                "accept_dpa": true
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "an empty email without use_fake_email is still refused: {again}"
    );
}

#[tokio::test]
async fn fake_mail_is_absent_when_turned_off() {
    let env = TestEnv::start_with(|settings| settings.fake_mail.enabled = false).await;
    let (status, availability) = fake(&env, Method::GET, "/v1/fake-mail/status", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(availability, json!({ "enabled": false, "domain": null }));
    let (status, _) = fake(
        &env,
        Method::POST,
        "/v1/fake-mail/mailboxes",
        None,
        Some(json!({ "display_name": "Ayesha" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = fake(
        &env,
        Method::POST,
        "/v1/fake-mail/auth/login",
        None,
        Some(json!({ "address": "a.b.cdef@fakemail.localhost", "password": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = env
        .platform_post(
            "/v1/signup",
            json!({
                "organization": {
                    "name": "No Fakes School", "slug": "nofakes", "kind": "school",
                    "country_code": "PK", "timezone": "Asia/Karachi", "default_locale": "en",
                    "size_band": "1-100", "contact_phone": "+92-42-1234567"
                },
                "admin": { "display_name": "Hina", "use_fake_email": true, "password": PASSWORD },
                "accept_terms": true,
                "accept_dpa": true
            }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // And a fake-looking address is just an address: it goes out by SMTP.
    env.organization("realmail", "owner@realmail.edu.pk").await;
    assert!(env.outbox.last_to("owner@realmail.edu.pk").is_some());
}
