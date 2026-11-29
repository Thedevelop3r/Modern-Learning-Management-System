//! Organisation branding: logo, primary/secondary colours (PLAN.md §6) -- against a real database and object storage, see
//! `common::TestEnv`. The pre-existing `code` field (and its own
//! permission gate) is already covered by `administration.rs`; this file
//! covers only branding.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn branding_is_set_uploaded_and_cleared() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("brand", "owner@brand.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // Nothing set yet.
    let (status, organization) = send(Method::GET, "/v1/organization", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{organization}");
    assert!(organization["logo_url"].is_null());
    assert!(organization["primary_color"].is_null());
    assert!(organization["secondary_color"].is_null());

    // A teacher, with no `org.settings.manage`.
    let (status, teacher) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Tariq", "last_name": "Aziz",
            "email": "tariq.teacher@brand.edu.pk", "roles": [{"role": "teacher"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{teacher}");
    let teacher_temp = text(&teacher["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "tariq.teacher@brand.edu.pk", "password": teacher_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let teacher_temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&teacher_temp_token),
        Some(json!({"current_password": teacher_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let teacher_token = env.login(&host, "tariq.teacher@brand.edu.pk").await;

    // Colours: a teacher can't set them; an invalid one is rejected; a
    // valid pair round-trips.
    let (status, forbidden) = send(
        Method::PATCH,
        "/v1/organization",
        &teacher_token,
        Some(json!({"primary_color": "#0B5FFF"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    let (status, invalid) = send(
        Method::PATCH,
        "/v1/organization",
        &owner,
        Some(json!({"primary_color": "blue"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{invalid}");

    let (status, updated) = send(
        Method::PATCH,
        "/v1/organization",
        &owner,
        Some(json!({"primary_color": "#0b5fff", "secondary_color": "#F2A900"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["primary_color"], "#0B5FFF");
    assert_eq!(updated["secondary_color"], "#F2A900");

    // Clearing one leaves the other untouched.
    let (status, cleared) = send(
        Method::PATCH,
        "/v1/organization",
        &owner,
        Some(json!({"secondary_color": null})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["primary_color"], "#0B5FFF");
    assert!(cleared["secondary_color"].is_null());

    // Logo: an unsupported content type is rejected.
    let (status, bad_type) = send(
        Method::POST,
        "/v1/organization/logo",
        &owner,
        Some(json!({"file_name": "logo.pdf", "content_type": "application/pdf", "file_size": 9})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_type}");

    // A real upload, then a real download through the URL `GET
    // /v1/organization` hands back.
    let (status, upload) = send(
        Method::POST,
        "/v1/organization/logo",
        &owner,
        Some(json!({"file_name": "logo.png", "content_type": "image/png", "file_size": 9})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{upload}");
    let upload_url = text(&upload["upload_url"]);
    let logo_bytes = b"png bytes".to_vec();
    let put_bytes = logo_bytes.clone();
    let put = tokio::task::spawn_blocking(move || {
        ureq::put(&upload_url)
            .content_type("image/png")
            .send(put_bytes.as_slice())
    })
    .await
    .expect("join")
    .expect("upload succeeds");
    assert!(put.status().is_success());

    let (status, with_logo) = send(Method::GET, "/v1/organization", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{with_logo}");
    let logo_url = text(&with_logo["logo_url"]);
    let mut response = tokio::task::spawn_blocking(move || ureq::get(&logo_url).call())
        .await
        .expect("join")
        .expect("download succeeds");
    let downloaded = response.body_mut().read_to_vec().expect("bytes");
    assert_eq!(downloaded, logo_bytes);

    // Removing it clears the URL.
    let (status, _) = send(Method::DELETE, "/v1/organization/logo", &owner, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, without_logo) = send(Method::GET, "/v1/organization", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{without_logo}");
    assert!(without_logo["logo_url"].is_null());
}
