//! The admission portal end to end (docs/plans/0001-signup-admissions-mail.md
//! §3.4–§7), against a real database: the portal's content, questions and
//! announcements; applicant accounts with their own or a fake email; codes;
//! applying, reviewing, withdrawing; the automatic emails; and isolation
//! between applicants, staff and organisations.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{TestEnv, call, send};
use mlms_fakemail::{Folder, ListQuery};
use serde_json::{Value, json};

const APPLICANT_PASSWORD: &str = "applicant password 2026";

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// The 6-digit code in the newest email to `to` ("123456 is your …").
fn code_from_outbox(env: &TestEnv, to: &str) -> String {
    let email = env.outbox.last_to(to).expect("a code email");
    email
        .subject
        .split_whitespace()
        .next()
        .expect("code")
        .to_owned()
}

async fn programs(env: &TestEnv, host: &str, owner: &str) -> (String, String) {
    let mut ids = Vec::new();
    for (code, name) in [("BSCS", "BS Computer Science"), ("BBA", "BBA")] {
        let (status, program) = call(
            &env.lms,
            Method::POST,
            host,
            "/v1/programs",
            Some(owner),
            Some(json!({ "code": code, "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{program}");
        ids.push(text(&program["id"]));
    }
    (ids[0].clone(), ids[1].clone())
}

/// Signs an applicant up with their own email and verifies it: their token.
async fn verified_applicant(env: &TestEnv, host: &str, name: &str, email: &str) -> String {
    let (status, created) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/applicant/signup",
        None,
        Some(json!({ "display_name": name, "email": email, "password": APPLICANT_PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let code = code_from_outbox(env, email);
    let (status, session) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/applicant/verify",
        None,
        Some(json!({ "email": email, "code": code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    text(&session["access_token"])
}

#[tokio::test]
async fn applicants_apply_through_the_portal_and_hear_back() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let (bscs, bba) = programs(&env, &host, &owner).await;
    let staff = |method: Method, uri: &str, body: Option<Value>| {
        let (host, owner, uri) = (host.clone(), owner.clone(), uri.to_owned());
        let lms = env.lms.clone();
        async move { call(&lms, method, &host, &uri, Some(&owner), body).await }
    };

    // A new portal is closed, and the old anonymous endpoint is off.
    let (status, portal) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/public/admission-portal",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portal}");
    assert_eq!(portal["accepting_applications"], false);
    assert_eq!(portal["organization_slug"], "lgs");
    assert_eq!(portal["fake_email_available"], true);
    assert_eq!(portal["programs"].as_array().expect("programs").len(), 2);
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/public/applications",
        None,
        Some(json!({ "program_id": bscs, "first_name": "A", "last_name": "B", "email": "a@b.pk" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Staff set the portal up: content, dates, questions, an announcement.
    let (status, settings) = staff(
        Method::PUT,
        "/v1/admission-portal",
        Some(json!({
            "is_open": true, "require_account": true,
            "headline": "Admissions 2027", "intro": "Welcome.\nApply below.",
            "requirements": "Matric certificate", "contact_email": "Admissions@LGS.edu.pk",
            "contact_phone": "+92-42-1234567", "opens_on": "2026-01-01", "closes_on": "2099-12-31"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["accepting_applications"], true);
    assert_eq!(settings["contact_email"], "admissions@lgs.edu.pk");
    let (status, _) = staff(
        Method::PUT,
        "/v1/admission-portal",
        Some(json!({ "is_open": true, "require_account": true, "opens_on": "2027-01-02", "closes_on": "2027-01-01" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "closing before opening"
    );

    let mut field_ids = Vec::new();
    for body in [
        json!({ "label": "Why do you want to join?", "field_type": "textarea", "required": true }),
        json!({ "label": "Matric marks", "field_type": "number", "required": true, "program_id": bscs }),
        json!({ "label": "Hostel", "field_type": "select", "options": ["Yes", "No"] }),
        json!({ "label": "I confirm the details are true", "field_type": "checkbox", "required": true }),
    ] {
        let (status, field) = staff(Method::POST, "/v1/admission-form-fields", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{field}");
        field_ids.push(text(&field["id"]));
    }
    let (status, _) = staff(
        Method::POST,
        "/v1/admission-form-fields",
        Some(json!({ "label": "Pick one", "field_type": "select", "options": ["Only"] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = staff(
        Method::POST,
        "/v1/portal-announcements",
        Some(json!({ "title": "Open day", "body": "Saturday 10am" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (_, portal) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/public/admission-portal",
        None,
        None,
    )
    .await;
    assert_eq!(portal["accepting_applications"], true);
    assert_eq!(portal["headline"], "Admissions 2027");
    assert_eq!(portal["form_fields"].as_array().expect("fields").len(), 4);
    assert_eq!(portal["announcements"][0]["title"], "Open day");

    // Sign up with a real email: a code by email, wrong codes counted.
    let email = "ayesha@example.com";
    let (status, created) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/signup",
        None,
        Some(json!({ "display_name": "Ayesha Malik", "email": " Ayesha@Example.com ", "password": APPLICANT_PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["email"], email);
    assert!(created.get("fake_mailbox").is_none());
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/signup",
        None,
        Some(json!({ "display_name": "Again", "email": email, "password": APPLICANT_PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/login",
        None,
        Some(json!({ "email": email, "password": APPLICANT_PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "unverified");
    let code = code_from_outbox(&env, email);
    assert_eq!(code.len(), 6);
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/verify",
        None,
        Some(json!({ "email": email, "code": wrong })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, session) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/verify",
        None,
        Some(json!({ "email": email, "code": code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    assert_eq!(session["applicant"]["email_verified"], true);
    let ayesha = text(&session["access_token"]);
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/verify",
        None,
        Some(json!({ "email": email, "code": code })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a code works once"
    );

    // Applicant and member tokens never cross.
    let (status, _) = call(&env.lms, Method::GET, &host, "/v1/me", Some(&ayesha), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/applications",
        Some(&ayesha),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/applicant/me",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Applying: required answers enforced, one live application per program.
    let apply = |token: String, body: Value| {
        let (host, lms) = (host.clone(), env.lms.clone());
        async move {
            call(
                &lms,
                Method::POST,
                &host,
                "/v1/applicant/applications",
                Some(&token),
                Some(body),
            )
            .await
        }
    };
    let answers = json!([
        { "field_id": field_ids[0], "value": "Physics" },
        { "field_id": field_ids[1], "value": "910" },
        { "field_id": field_ids[2], "value": "No" },
        { "field_id": field_ids[3], "value": "true" }
    ]);
    let (status, _) = apply(
        ayesha.clone(),
        json!({ "program_id": bscs, "first_name": "Ayesha", "last_name": "Malik",
                "answers": [{ "field_id": field_ids[0], "value": "Physics" }, { "field_id": field_ids[3], "value": "true" }] }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "matric marks are required for BSCS"
    );
    let (status, application) = apply(
        ayesha.clone(),
        json!({ "program_id": bscs, "first_name": "Ayesha", "last_name": "Malik",
                "date_of_birth": "2008-04-12", "answers": answers }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{application}");
    assert_eq!(application["status"], "submitted");
    assert_eq!(application["answers"].as_array().expect("answers").len(), 4);
    assert_eq!(
        application["answers"][3],
        json!({ "label": "I confirm the details are true", "value": "Yes" })
    );
    let application_id = text(&application["id"]);
    let received = env.outbox.last_to(email).expect("received email");
    assert_eq!(
        received.subject,
        "We received your application to lgs school"
    );
    assert!(
        received.text.contains("BS Computer Science"),
        "{}",
        received.text
    );
    assert!(
        received
            .text
            .contains("http://localhost:3000/apply?tenant=lgs"),
        "{}",
        received.text
    );
    let (status, _) = apply(
        ayesha.clone(),
        json!({ "program_id": bscs, "first_name": "Ayesha", "last_name": "Malik", "answers": answers }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // A second applicant, with a fake inbox: the code lands there.
    let (status, fake_signup) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/signup",
        None,
        Some(json!({ "display_name": "Omar Khan", "use_fake_email": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{fake_signup}");
    let omar_email = text(&fake_signup["fake_mailbox"]["address"]);
    let omar_password = text(&fake_signup["fake_mailbox"]["password"]);
    assert_eq!(fake_signup["email"], omar_email.as_str());
    assert!(env.outbox.last_to(&omar_email).is_none());
    let fake = env.state.fake_mail.clone().expect("fake mail");
    let mailbox = fake
        .authenticate(&omar_email, &omar_password)
        .await
        .expect("auth")
        .expect("inbox");
    let inbox = fake
        .list(
            mailbox.id,
            &ListQuery {
                folder: Folder::Inbox,
                search: None,
                unread_only: false,
                before: None,
                limit: 10,
            },
        )
        .await
        .expect("list");
    assert_eq!(inbox.len(), 1);
    let omar_code = text(&json!(inbox[0].subject.split_whitespace().next()));
    let (status, session) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/verify",
        None,
        Some(json!({ "email": omar_email, "code": omar_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    assert_eq!(session["applicant"]["uses_fake_email"], true);
    let omar = text(&session["access_token"]);
    let (status, omar_application) = apply(
        omar.clone(),
        json!({ "program_id": bba, "first_name": "Omar", "last_name": "Khan",
                "answers": [{ "field_id": field_ids[0], "value": "Business" }, { "field_id": field_ids[3], "value": "yes" }] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{omar_application}");
    let omar_application_id = text(&omar_application["id"]);

    // Applicants only ever see their own.
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/applicant/applications/{application_id}"),
        Some(&omar),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, mine) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/applicant/applications",
        Some(&omar),
        None,
    )
    .await;
    assert_eq!(mine.as_array().expect("mine").len(), 1);

    // Staff see where each came from, with the answers.
    let (_, queue) = staff(Method::GET, "/v1/applications", None).await;
    let omar_row = queue
        .as_array()
        .expect("queue")
        .iter()
        .find(|a| a["id"] == omar_application_id.as_str())
        .expect("omar's application");
    assert_eq!(omar_row["uses_fake_email"], true);
    assert!(omar_row["applicant_id"].is_string());
    let (_, detail) = staff(
        Method::GET,
        &format!("/v1/applications/{application_id}"),
        None,
    )
    .await;
    assert_eq!(
        detail["answers"][1],
        json!({ "label": "Matric marks", "value": "910" })
    );

    // The organisation rewords one email; review steps send emails.
    let (status, templates) = staff(Method::GET, "/v1/mail-templates", None).await;
    assert_eq!(status, StatusCode::OK, "{templates}");
    assert_eq!(
        templates["templates"].as_array().expect("templates").len(),
        6
    );
    let (status, saved) = staff(
        Method::PUT,
        "/v1/mail-templates/application_under_review",
        Some(json!({ "subject": "{{applicant_name}}: we're reading it", "body": "Hi {{applicant_name}}, {{program}} is under review. {{notes}}" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["customised"], true);
    let (status, _) = staff(
        Method::PATCH,
        &format!("/v1/applications/{application_id}/status"),
        Some(json!({ "status": "under_review", "notes": "Interview next week." })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let review_email = env.outbox.last_to(email).expect("review email");
    assert_eq!(review_email.subject, "Ayesha Malik: we're reading it");
    assert!(
        review_email
            .text
            .contains("BS Computer Science is under review. Interview next week.")
    );
    let (status, _) = staff(
        Method::PUT,
        &format!("/v1/applications/{application_id}/entrance-test"),
        Some(json!({ "test_date": "2027-02-01", "starts_at": "09:00", "ends_at": "11:00", "room": "Hall A" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let test_email = env.outbox.last_to(email).expect("test email");
    assert_eq!(
        test_email.subject,
        "Your entrance test for BS Computer Science"
    );
    assert!(
        test_email.text.contains("09:00 – 11:00"),
        "{}",
        test_email.text
    );
    assert!(test_email.text.contains("Hall A"));
    let (_, mine) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/applicant/applications/{application_id}"),
        Some(&ayesha),
        None,
    )
    .await;
    assert_eq!(mine["status"], "under_review");
    assert_eq!(mine["entrance_test_room"], "Hall A");
    assert!(
        mine["review_notes"].is_null(),
        "notes are shown once decided"
    );

    // Rejection reaches the fake inbox; the applicant sees the decision.
    let (status, _) = staff(
        Method::PATCH,
        &format!("/v1/applications/{omar_application_id}/status"),
        Some(json!({ "status": "rejected", "notes": "Seats are full." })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let inbox = fake
        .list(
            mailbox.id,
            &ListQuery {
                folder: Folder::Inbox,
                search: Some("place".into()),
                unread_only: false,
                before: None,
                limit: 10,
            },
        )
        .await
        .expect("list");
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    assert_eq!(inbox[0].subject, "About your application to lgs school");
    let (_, mine) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/applicant/applications/{omar_application_id}"),
        Some(&omar),
        None,
    )
    .await;
    assert_eq!(mine["status"], "rejected");
    assert_eq!(mine["review_notes"], "Seats are full.");
    let withdraw = |token: &str, id: &str| {
        let (host, lms, token, id) = (
            host.clone(),
            env.lms.clone(),
            token.to_owned(),
            id.to_owned(),
        );
        async move {
            call(
                &lms,
                Method::POST,
                &host,
                &format!("/v1/applicant/applications/{id}/withdraw"),
                Some(&token),
                Some(json!({})),
            )
            .await
        }
    };
    let (status, _) = withdraw(&omar, &omar_application_id).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "already decided");

    // Withdrawing, and nothing can be decided after that.
    let (status, withdrawn) = withdraw(&ayesha, &application_id).await;
    assert_eq!(status, StatusCode::OK, "{withdrawn}");
    assert_eq!(withdrawn["status"], "withdrawn");
    let (status, _) = staff(
        Method::PATCH,
        &format!("/v1/applications/{application_id}/status"),
        Some(json!({ "status": "rejected" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, funnel) = staff(Method::GET, "/v1/applications/funnel", None).await;
    assert_eq!(funnel["withdrawn"], 1);
    assert_eq!(funnel["rejected"], 1);
    // ... and a withdrawn application frees the program for a new one.
    let (status, _) = apply(
        ayesha.clone(),
        json!({ "program_id": bscs, "first_name": "Ayesha", "last_name": "Malik", "answers": answers }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Closing the portal stops new applications.
    let (status, _) = staff(
        Method::PUT,
        "/v1/admission-portal",
        Some(json!({ "is_open": false, "require_account": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = apply(
        omar.clone(),
        json!({ "program_id": bscs, "first_name": "Omar", "last_name": "Khan", "answers": answers }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A forgotten password: reset by code ends old sessions.
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/forgot-password",
        None,
        Some(json!({ "email": email })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let reset_email = env.outbox.last_to(email).expect("reset email");
    assert!(
        reset_email.subject.contains("password reset code"),
        "{}",
        reset_email.subject
    );
    let reset_code = code_from_outbox(&env, email);
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/reset-password",
        None,
        Some(json!({ "email": email, "code": reset_code, "new_password": "a brand new applicant pw" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/applicant/me",
        Some(&ayesha),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "the old session ended");
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/login",
        None,
        Some(json!({ "email": email, "password": "a brand new applicant pw" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // An unknown email gets the same answer as a known one.
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/forgot-password",
        None,
        Some(json!({ "email": "nobody@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Members without admissions.review can't touch the portal's settings.
    let teacher = env
        .user_with_role(&host, "teacher@lgs.edu.pk", "Tariq", "teacher")
        .await;
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/admission-portal",
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_applicant_belongs_to_one_organisation() {
    let env = TestEnv::start().await;
    let (lgs, lgs_owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let (hps, _) = env.organization("hps", "owner@hps.edu.pk").await;
    let _ = programs(&env, &lgs, &lgs_owner).await;

    let token = verified_applicant(&env, &lgs, "Sana", "sana@example.com").await;
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &lgs,
        "/v1/applicant/me",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &hps,
        "/v1/applicant/me",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "another organisation's applicant"
    );
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &hps,
        "/v1/applicant/login",
        None,
        Some(json!({ "email": "sana@example.com", "password": APPLICANT_PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // With require_account off, the old anonymous endpoint works again.
    let (status, _) = call(
        &env.lms,
        Method::PUT,
        &lgs,
        "/v1/admission-portal",
        Some(&lgs_owner),
        Some(json!({ "is_open": true, "require_account": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, portal) = call(
        &env.lms,
        Method::GET,
        &lgs,
        "/v1/public/admission-portal",
        None,
        None,
    )
    .await;
    let program = text(&portal["programs"][0]["id"]);
    let (status, body) = send(
        &env.lms,
        Request::post("/v1/public/applications")
            .header(header::HOST, lgs.as_str())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "program_id": program, "first_name": "Anon", "last_name": "Y", "email": "anon@example.com" })
                    .to_string(),
            ))
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn fake_email_signup_needs_fake_mail_on() {
    let env = TestEnv::start_with(|settings| settings.fake_mail.enabled = false).await;
    let (host, _) = env.organization("nofake", "owner@nofake.edu.pk").await;
    let (_, portal) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/public/admission-portal",
        None,
        None,
    )
    .await;
    assert_eq!(portal["fake_email_available"], false);
    let (status, body) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/signup",
        None,
        Some(json!({ "display_name": "Omar", "use_fake_email": true })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

/// The whole point of the portal (docs/plans/0001 §7, flows 6–8): an
/// accepted applicant becomes a student whose sign-in is a new LMS address
/// with a real mailbox; the temporary password reaches the applicant's own
/// (here, fake) inbox, and a welcome waits in the new mailbox.
#[tokio::test]
async fn an_accepted_applicant_gets_an_lms_account_and_mailbox() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let (bscs, _) = programs(&env, &host, &owner).await;
    let (status, _) = call(
        &env.lms,
        Method::PUT,
        &host,
        "/v1/admission-portal",
        Some(&owner),
        Some(json!({ "is_open": true, "require_account": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A fake-email applicant applies.
    let (_, signup) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/signup",
        None,
        Some(json!({ "display_name": "Ayesha Malik", "use_fake_email": true })),
    )
    .await;
    let fake_address = text(&signup["fake_mailbox"]["address"]);
    let fake_password = text(&signup["fake_mailbox"]["password"]);
    let fake = env.state.fake_mail.clone().expect("fake mail");
    let inbox = fake
        .authenticate(&fake_address, &fake_password)
        .await
        .expect("auth")
        .expect("inbox");
    let newest = |search: &str| {
        let fake = fake.clone();
        let search = search.to_owned();
        let id = inbox.id;
        async move {
            let found = fake
                .list(
                    id,
                    &ListQuery {
                        folder: Folder::Inbox,
                        search: Some(search),
                        unread_only: false,
                        before: None,
                        limit: 1,
                    },
                )
                .await
                .expect("list");
            let summary = found.into_iter().next().expect("a message");
            fake.read(id, summary.id)
                .await
                .expect("read")
                .expect("message")
        }
    };
    let code = newest("verification")
        .await
        .subject
        .split_whitespace()
        .next()
        .expect("code")
        .to_owned();
    let (_, session) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/verify",
        None,
        Some(json!({ "email": fake_address, "code": code })),
    )
    .await;
    let applicant = text(&session["access_token"]);
    let (status, application) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/applications",
        Some(&applicant),
        Some(json!({ "program_id": bscs, "first_name": "Ayesha", "last_name": "Malik", "date_of_birth": "2004-01-10" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{application}");
    let application_id = text(&application["id"]);

    // Accepted: the student's sign-in is their new LMS address.
    let (status, admitted) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/applications/{application_id}/accept"),
        Some(&owner),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let lms_address = text(&admitted["student"]["email"]);
    assert!(
        lms_address.ends_with("@lgs.mail.modernlms.test"),
        "{lms_address}"
    );
    assert_eq!(admitted["credentials_sent"], true);
    let temporary = text(&admitted["temporary_password"]);

    // The sign-in details are in the fake inbox, not SMTP.
    let details = newest("sign-in").await;
    assert_eq!(
        details.subject,
        "Welcome to lgs school: your sign-in details"
    );
    assert!(details.body.contains(&lms_address), "{}", details.body);
    assert!(details.body.contains(&temporary), "{}", details.body);
    assert!(
        details.body.contains("http://localhost:3000/?tenant=lgs"),
        "{}",
        details.body
    );
    assert!(env.outbox.last_to(&fake_address).is_none());

    // The applicant's dashboard shows the new address.
    let (_, mine) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/applicant/applications/{application_id}"),
        Some(&applicant),
        None,
    )
    .await;
    assert_eq!(mine["status"], "accepted");
    assert_eq!(mine["lms_email"], lms_address.as_str());

    // First sign-in with the LMS address and temporary password, then a new password.
    let new_password = "ayesha own password 2026";
    let (status, first) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({ "login": lms_address, "password": temporary })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first_token = text(&first["access_token"]);
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/mail/mailboxes",
        Some(&first_token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the temporary password must be changed first"
    );
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&first_token),
        Some(json!({ "current_password": temporary, "new_password": new_password })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, signed_in) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({ "login": lms_address, "password": new_password })),
    )
    .await;
    let student = text(&signed_in["access_token"]);

    // The mailbox is theirs, with the welcome from admissions@ in it.
    let (_, boxes) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/mail/mailboxes",
        Some(&student),
        None,
    )
    .await;
    assert_eq!(boxes.as_array().expect("boxes").len(), 1);
    assert_eq!(boxes[0]["address"], lms_address.as_str());
    assert_eq!(boxes[0]["unread"], 1);
    let student_box = text(&boxes[0]["id"]);
    let (_, inbox_list) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/mail/mailboxes/{student_box}/messages"),
        Some(&student),
        None,
    )
    .await;
    assert_eq!(inbox_list[0]["subject"], "Welcome to lgs school");
    assert_eq!(
        inbox_list[0]["from_address"],
        "admissions@lgs.mail.modernlms.test"
    );
    assert_eq!(inbox_list[0]["from_name"], "lgs school Admissions");

    // ... and replying reaches the admissions team.
    let (status, _) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/mail/mailboxes/{student_box}/messages"),
        Some(&student),
        Some(json!({ "to": ["admissions@lgs.mail.modernlms.test"], "subject": "Re: Welcome", "body": "Thank you!" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, owner_boxes) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/mail/mailboxes",
        Some(&owner),
        None,
    )
    .await;
    let admissions_box = owner_boxes
        .as_array()
        .expect("boxes")
        .iter()
        .find(|b| b["address"] == "admissions@lgs.mail.modernlms.test")
        .map(|b| text(&b["id"]))
        .expect("admissions@");
    let (_, replies) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/mail/mailboxes/{admissions_box}/messages?q=thank"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(replies[0]["from_address"], lms_address.as_str());

    // A real-email applicant's details go out by SMTP to their own address.
    let real = verified_applicant(&env, &host, "Omar Khan", "omar@example.com").await;
    let (_, application) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/applicant/applications",
        Some(&real),
        Some(json!({ "program_id": bscs, "first_name": "Omar", "last_name": "Khan", "date_of_birth": "2003-05-01" })),
    )
    .await;
    let (_, admitted) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/applications/{}/accept", text(&application["id"])),
        Some(&owner),
        Some(json!({})),
    )
    .await;
    let omar_address = text(&admitted["student"]["email"]);
    assert!(
        omar_address.ends_with("@lgs.mail.modernlms.test"),
        "{omar_address}"
    );
    assert_ne!(omar_address, lms_address);
    let email = env
        .outbox
        .last_to("omar@example.com")
        .expect("details by SMTP");
    assert!(email.text.contains(&omar_address));
}
