//! Certificate templates, issuance and their public verification endpoint
//! (PLAN.md §6's last clause), against a real database.

use crate::common;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use tower::ServiceExt;

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// Downloads a PDF endpoint directly (`common::call` only parses JSON
/// bodies), returning the status, the `X-Verification-Code` header (if
/// any) and the raw response bytes.
async fn get_pdf(
    lms: &axum::Router,
    host: &str,
    uri: &str,
    token: &str,
) -> (StatusCode, Option<String>, Vec<u8>) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, host)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .expect("request");
    let response = lms.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let verification_code = response
        .headers()
        .get("x-verification-code")
        .map(|value| value.to_str().expect("ascii header").to_owned());
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body")
        .to_vec();
    (status, verification_code, bytes)
}

/// Logs a freshly created account in for real: it starts with a random
/// temporary password, which must be changed before `env.login` (which
/// assumes `PASSWORD` already) will work.
async fn change_temp_password(lms: &axum::Router, host: &str, login: &str, temp_password: &str) {
    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": login, "password": temp_password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": temp_password, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_certificate_is_defined_issued_downloaded_and_verified() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("cert", "owner@cert.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // A teacher, with no org.settings.manage or student.admit of their own.
    let (status, teacher) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Tariq", "last_name": "Aziz",
            "email": "tariq.teacher@cert.edu.pk", "roles": [{"role": "teacher"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{teacher}");
    change_temp_password(
        lms,
        &host,
        "tariq.teacher@cert.edu.pk",
        &text(&teacher["temporary_password"]),
    )
    .await;
    let teacher_token = env.login(&host, "tariq.teacher@cert.edu.pk").await;

    // Validation before anything real is created.
    let (status, bad_title) = send(
        Method::POST,
        "/v1/certificate-templates",
        &owner,
        Some(json!({"title": "  ", "body": "Awarded to {name}.", "kind": "certificate"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_title}");
    let (status, bad_kind) = send(
        Method::POST,
        "/v1/certificate-templates",
        &owner,
        Some(json!({"title": "Poster", "body": "Body", "kind": "poster"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_kind}");

    // A teacher without org.settings.manage can't define one.
    let (status, refused) = send(
        Method::POST,
        "/v1/certificate-templates",
        &teacher_token,
        Some(json!({
            "title": "Certificate of Achievement", "body": "Awarded to {name}.",
            "kind": "certificate"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // The owner defines a template with all three placeholders.
    let (status, template) = send(
        Method::POST,
        "/v1/certificate-templates",
        &owner,
        Some(json!({
            "title": "Certificate of Achievement",
            "body": "Awarded to {name} by {organization} on {date} for outstanding performance.",
            "kind": "certificate"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{template}");
    let template_id = text(&template["id"]);
    assert_eq!(template["kind"], "certificate");

    // Anyone signed in can see the template list (to pick from when issuing).
    let (status, templates) = send(
        Method::GET,
        "/v1/certificate-templates",
        &teacher_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(templates.as_array().expect("array").len(), 1);

    // A student to issue the certificate to.
    let (status, aisha) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Aisha", "last_name": "Noor"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{aisha}");
    let aisha_id = text(&aisha["student"]["user_id"]);
    change_temp_password(
        lms,
        &host,
        "aisha.noor",
        &text(&aisha["temporary_password"]),
    )
    .await;
    let aisha_token = env.login(&host, "aisha.noor").await;

    // A teacher without student.admit can't issue one.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/students/{aisha_id}/certificates"),
        &teacher_token,
        Some(json!({"template_id": template_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Issuing from an unknown template 404s.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/students/{aisha_id}/certificates"),
        &owner,
        Some(json!({"template_id": "00000000-0000-0000-0000-000000000000"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");

    // The owner issues the certificate: placeholders are substituted and frozen.
    let (status, issuance) = send(
        Method::POST,
        &format!("/v1/students/{aisha_id}/certificates"),
        &owner,
        Some(json!({"template_id": template_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issuance}");
    let certificate_id = text(&issuance["id"]);
    assert_eq!(issuance["rendered_title"], "Certificate of Achievement");

    // It shows up on the student's own record...
    let (status, list) = send(
        Method::GET,
        &format!("/v1/students/{aisha_id}/certificates"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list = list.as_array().expect("array");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], certificate_id);

    // ...and a teacher without user.view/student.admit for this student can't see it.
    let (status, refused) = send(
        Method::GET,
        &format!("/v1/students/{aisha_id}/certificates"),
        &teacher_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // ...and Aisha sees it herself via /v1/me/certificates.
    let (status, mine) = send(Method::GET, "/v1/me/certificates", &aisha_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine.as_array().expect("array").len(), 1);

    // The owner downloads the PDF: a real file, carrying a verification code.
    let (status, code1, bytes) = get_pdf(
        lms,
        &host,
        &format!("/v1/students/{aisha_id}/certificates/{certificate_id}/pdf"),
        &owner,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF"));
    let code1 = code1.expect("verification code header");

    // Aisha can download her own certificate too, and gets a fresh code
    // each time (mirroring report_cards.rs's own per-download precedent).
    let (status, code2, bytes) = get_pdf(
        lms,
        &host,
        &format!("/v1/me/certificates/{certificate_id}/pdf"),
        &aisha_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF"));
    let code2 = code2.expect("verification code header");
    assert_ne!(code1, code2, "each download gets its own verification code");

    // Anyone can verify either code without logging in.
    let (status, verified) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/verify/certificates/{code1}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert_eq!(verified["student_name"], "Aisha Noor");
    assert_eq!(verified["rendered_title"], "Certificate of Achievement");
    assert!(
        verified["rendered_body"]
            .as_str()
            .expect("string")
            .contains("Awarded to Aisha Noor by"),
        "{verified}"
    );

    let (status, verified) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/verify/certificates/{code2}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert_eq!(verified["student_name"], "Aisha Noor");

    // An unknown code doesn't exist.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/verify/certificates/not-a-real-code",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A second department's teacher, scoped there and nowhere else, can't
    // touch Aisha's certificates -- the usual cross-department isolation
    // check (an unscoped role would default to organisation-wide and
    // defeat this negative test).
    let (status, other_dept) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"name": "Physics", "code": "phys"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{other_dept}");
    let other_dept_id = text(&other_dept["id"]);
    let (status, outsider) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Basit", "last_name": "Outsider",
            "email": "basit.outsider@cert.edu.pk",
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": other_dept_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{outsider}");
    change_temp_password(
        lms,
        &host,
        "basit.outsider@cert.edu.pk",
        &text(&outsider["temporary_password"]),
    )
    .await;
    let outsider_token = env.login(&host, "basit.outsider@cert.edu.pk").await;
    let (status, refused) = send(
        Method::GET,
        &format!("/v1/students/{aisha_id}/certificates"),
        &outsider_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/students/{aisha_id}/certificates"),
        &outsider_token,
        Some(json!({"template_id": template_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // The owner edits the template...
    let (status, updated) = send(
        Method::PUT,
        &format!("/v1/certificate-templates/{template_id}"),
        &owner,
        Some(json!({"title": "Certificate of Excellence", "body": "Awarded to {name}."})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["title"], "Certificate of Excellence");

    // ...which doesn't change the certificate already issued (frozen text).
    let (status, list) = send(
        Method::GET,
        &format!("/v1/students/{aisha_id}/certificates"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        list.as_array().expect("array")[0]["rendered_title"],
        "Certificate of Achievement"
    );

    // Deleting the template doesn't touch the issued certificate either.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/certificate-templates/{template_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, list) = send(
        Method::GET,
        &format!("/v1/students/{aisha_id}/certificates"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        list.as_array().expect("array")[0]["rendered_title"],
        "Certificate of Achievement"
    );

    // An ID card is the same machinery under a different kind: its own
    // small portrait PDF layout, but identical templates/issue/download/
    // verify behaviour.
    let (status, id_card_template) = send(
        Method::POST,
        "/v1/certificate-templates",
        &owner,
        Some(json!({"title": "Student ID Card", "body": "Grade 10", "kind": "id_card"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{id_card_template}");
    assert_eq!(id_card_template["kind"], "id_card");
    let id_card_template_id = text(&id_card_template["id"]);

    let (status, id_card_issuance) = send(
        Method::POST,
        &format!("/v1/students/{aisha_id}/certificates"),
        &owner,
        Some(json!({"template_id": id_card_template_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{id_card_issuance}");
    assert_eq!(id_card_issuance["kind"], "id_card");
    let id_card_id = text(&id_card_issuance["id"]);

    let (status, id_card_code, id_card_bytes) = get_pdf(
        lms,
        &host,
        &format!("/v1/students/{aisha_id}/certificates/{id_card_id}/pdf"),
        &owner,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(id_card_bytes.starts_with(b"%PDF"));
    let id_card_code = id_card_code.expect("verification code header");

    let (status, verified) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/verify/certificates/{id_card_code}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{verified}");
    assert_eq!(verified["student_name"], "Aisha Noor");
    assert_eq!(verified["rendered_title"], "Student ID Card");
}
