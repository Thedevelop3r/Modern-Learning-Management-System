//! Public admissions applications (PLAN.md §6): a form submitted with no
//! account, an attached document uploaded to real MinIO, staff reviewing
//! the queue, and acceptance creating a real student account through the
//! same path direct admission uses. See `admissions.rs` (student accounts
//! admitted directly by staff) for the pre-existing, separate flow this
//! one feeds into.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

#[tokio::test]
async fn public_applications_are_reviewed_and_accepted() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("stu", "owner@stu.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: Option<&str>, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.map(str::to_owned));
        async move { call(lms, method, &host, &uri, token.as_deref(), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    // This test covers the anonymous application path, which a new
    // organisation's admission portal turns off (`require_account`).
    let (status, portal) = send(
        Method::PUT,
        "/v1/admission-portal",
        Some(&owner),
        Some(json!({"is_open": true, "require_account": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portal}");

    // A program to apply against.
    let (status, bscs) = send(
        Method::POST,
        "/v1/programs",
        Some(&owner),
        Some(json!({"code": "BSCS", "name": "BS Computer Science"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bscs}");
    let bscs_id = text(&bscs["id"]);
    let (status, grade5) = send(
        Method::POST,
        "/v1/programs",
        Some(&owner),
        Some(json!({"code": "GR5", "name": "Grade 5"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{grade5}");
    let grade5_id = text(&grade5["id"]);

    // Public programs list needs no token.
    let (status, programs) = send(Method::GET, "/v1/public/programs", None, None).await;
    assert_eq!(status, StatusCode::OK, "{programs}");
    assert_eq!(programs.as_array().map(Vec::len), Some(2));

    // Validation: blank/oversized names, bad email, bad date, unknown program.
    let base = json!({
        "program_id": bscs_id, "first_name": "Ayesha", "last_name": "Malik",
        "email": "ayesha.applicant@example.com"
    });
    let mut blank_name = base.clone();
    blank_name["first_name"] = json!("");
    let mut long_name = base.clone();
    long_name["last_name"] = json!("x".repeat(101));
    let mut bad_email = base.clone();
    bad_email["email"] = json!("not-an-email");
    let mut bad_date = base.clone();
    bad_date["date_of_birth"] = json!("12/04/2010");
    let mut no_program = base.clone();
    no_program["program_id"] = json!(uuid::Uuid::nil());
    for (body, why) in [
        (blank_name, "blank first_name"),
        (long_name, "oversized last_name"),
        (bad_email, "invalid email"),
        (bad_date, "invalid date"),
        (no_program, "no such program"),
    ] {
        let (status, response) =
            send(Method::POST, "/v1/public/applications", None, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{why}: {response}"
        );
    }

    // A minor applicant, with guardian details, and an attached document.
    let mut zoya = base.clone();
    zoya["program_id"] = json!(grade5_id);
    zoya["first_name"] = json!("Zoya");
    zoya["last_name"] = json!("Khan");
    zoya["date_of_birth"] = json!("2016-05-20");
    zoya["email"] = json!("zoya.applicant@example.com");
    zoya["guardian_name"] = json!("Ayesha Khan");
    zoya["guardian_email"] = json!("ayesha.guardian@example.com");
    zoya["guardian_phone"] = json!("+92 300 1234567");
    let (status, submitted) = send(Method::POST, "/v1/public/applications", None, Some(zoya)).await;
    assert_eq!(status, StatusCode::CREATED, "{submitted}");
    let zoya_application_id = text(&submitted["id"]);

    let (status, upload) = send(
        Method::POST,
        &format!("/v1/public/applications/{zoya_application_id}/documents"),
        None,
        Some(json!({"file_name": "birth-certificate.pdf", "content_type": "application/pdf", "file_size": 9})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{upload}");
    let upload_url = upload["upload_url"]
        .as_str()
        .expect("upload_url")
        .to_owned();
    let put_bytes = b"pdf bytes".to_vec();
    let put_url = upload_url.clone();
    let put = tokio::task::spawn_blocking(move || {
        ureq::put(&put_url)
            .content_type("application/pdf")
            .send(put_bytes.as_slice())
    })
    .await
    .expect("join")
    .expect("upload succeeds");
    assert!(put.status().is_success());

    // Uploading against an application that doesn't exist is a 404.
    let (status, missing) = send(
        Method::POST,
        &format!("/v1/public/applications/{}/documents", uuid::Uuid::new_v4()),
        None,
        Some(json!({"file_name": "x.pdf", "content_type": "application/pdf", "file_size": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");

    // An adult applicant with no guardian and no document.
    let mut hamza = base.clone();
    hamza["first_name"] = json!("Hamza");
    hamza["last_name"] = json!("Ali");
    hamza["email"] = json!("hamza.applicant@example.com");
    hamza["date_of_birth"] = json!("2000-01-31");
    let (status, hamza_submitted) =
        send(Method::POST, "/v1/public/applications", None, Some(hamza)).await;
    assert_eq!(status, StatusCode::CREATED, "{hamza_submitted}");
    let hamza_application_id = text(&hamza_submitted["id"]);

    // Reviewing needs admissions.review; a teacher has no such permission.
    let teacher = env
        .user_with_role(&host, "ali@stu.edu.pk", "Ali Raza", "teacher")
        .await;
    let (status, _) = send(Method::GET, "/v1/applications", Some(&teacher), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Accepting needs student.admit too: a custom role with only
    // admissions.review can review the queue but not admit.
    let (status, role) = send(
        Method::POST,
        "/v1/roles",
        Some(&owner),
        Some(json!({"name": "Reader", "permissions": ["admissions.review"]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{role}");
    let reader = env
        .user_with_role(&host, "reader@stu.edu.pk", "Reader Person", "reader")
        .await;
    let (status, reader_list) = send(Method::GET, "/v1/applications", Some(&reader), None).await;
    assert_eq!(status, StatusCode::OK, "{reader_list}");
    let (status, reader_accept) = send(
        Method::POST,
        &format!("/v1/applications/{hamza_application_id}/accept"),
        Some(&reader),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{reader_accept}");

    // The queue, filtered by status and program.
    let (status, all) = send(Method::GET, "/v1/applications", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all.as_array().map(Vec::len), Some(2));
    let (status, submitted_only) = send(
        Method::GET,
        "/v1/applications?status=submitted",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{submitted_only}");
    assert_eq!(submitted_only.as_array().map(Vec::len), Some(2));
    let (status, bscs_only) = send(
        Method::GET,
        &format!("/v1/applications?program_id={bscs_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bscs_only}");
    assert_eq!(bscs_only.as_array().map(Vec::len), Some(1));
    assert_eq!(
        bscs_only[0]["id"],
        hamza_application_id.clone(),
        "wrong app"
    );

    // Entrance test scheduling, scoring and the merit list built from it --
    // two fresh BSCS applicants so this doesn't disturb Hamza/Zoya's own
    // flow above.
    let mut basit = base.clone();
    basit["first_name"] = json!("Basit");
    basit["last_name"] = json!("Sheikh");
    basit["email"] = json!("basit.applicant@example.com");
    let (status, basit_submitted) =
        send(Method::POST, "/v1/public/applications", None, Some(basit)).await;
    assert_eq!(status, StatusCode::CREATED, "{basit_submitted}");
    let basit_application_id = text(&basit_submitted["id"]);
    let mut sana = base.clone();
    sana["first_name"] = json!("Sana");
    sana["last_name"] = json!("Tariq");
    sana["email"] = json!("sana.applicant@example.com");
    let (status, sana_submitted) =
        send(Method::POST, "/v1/public/applications", None, Some(sana)).await;
    assert_eq!(status, StatusCode::CREATED, "{sana_submitted}");
    let sana_application_id = text(&sana_submitted["id"]);

    // Invalid scheduling (ends before starts) and a teacher with no
    // admissions.review are both refused.
    let (status, bad_schedule) = send(
        Method::PUT,
        &format!("/v1/applications/{basit_application_id}/entrance-test"),
        Some(&owner),
        Some(json!({"test_date": "2026-11-02", "starts_at": "11:00", "ends_at": "09:00"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_schedule}");
    let (status, _) = send(
        Method::PUT,
        &format!("/v1/applications/{basit_application_id}/entrance-test"),
        Some(&teacher),
        Some(json!({"test_date": "2026-11-02", "starts_at": "09:00", "ends_at": "11:00"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A real schedule shows up on the application's own detail.
    let (status, scheduled) = send(
        Method::PUT,
        &format!("/v1/applications/{basit_application_id}/entrance-test"),
        Some(&owner),
        Some(
            json!({"test_date": "2026-11-02", "starts_at": "09:00", "ends_at": "11:00", "room": "Hall A"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{scheduled}");
    assert_eq!(scheduled["entrance_test_date"], "2026-11-02");
    assert_eq!(scheduled["entrance_test_starts_at"], "09:00");
    assert_eq!(scheduled["entrance_test_room"], "Hall A");

    // A negative score is rejected; real scores need no schedule of their
    // own to have been set first.
    let (status, negative_score) = send(
        Method::PUT,
        &format!("/v1/applications/{basit_application_id}/entrance-test/score"),
        Some(&owner),
        Some(json!({"score": -1})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{negative_score}");
    let (status, basit_scored) = send(
        Method::PUT,
        &format!("/v1/applications/{basit_application_id}/entrance-test/score"),
        Some(&owner),
        Some(json!({"score": 88.5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{basit_scored}");
    assert_eq!(basit_scored["entrance_test_score"], 88.5);
    let (status, sana_scored) = send(
        Method::PUT,
        &format!("/v1/applications/{sana_application_id}/entrance-test/score"),
        Some(&owner),
        Some(json!({"score": 95.0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sana_scored}");

    // The merit list ranks Sana ahead of Basit; Hamza (never scored) and
    // Grade 5's own applicants don't appear at all.
    let (status, merit) = send(
        Method::GET,
        &format!("/v1/applications/merit-list?program_id={bscs_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{merit}");
    let merit_entries = merit.as_array().expect("array");
    assert_eq!(merit_entries.len(), 2, "{merit_entries:?}");
    assert_eq!(
        merit_entries[0]["application_id"],
        sana_application_id.clone()
    );
    assert_eq!(merit_entries[0]["rank"], 1);
    assert_eq!(
        merit_entries[1]["application_id"],
        basit_application_id.clone()
    );
    assert_eq!(merit_entries[1]["rank"], 2);

    // Once decided, the entrance test can no longer be (re)scheduled.
    let (status, _) = send(
        Method::PATCH,
        &format!("/v1/applications/{basit_application_id}/status"),
        Some(&owner),
        Some(json!({"status": "rejected"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, reschedule_after_decided) = send(
        Method::PUT,
        &format!("/v1/applications/{basit_application_id}/entrance-test"),
        Some(&owner),
        Some(json!({"test_date": "2026-11-03", "starts_at": "09:00", "ends_at": "11:00"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{reschedule_after_decided}"
    );

    // Detail includes the attached document; download works.
    let (status, detail) = send(
        Method::GET,
        &format!("/v1/applications/{zoya_application_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["guardian_name"], "Ayesha Khan");
    assert_eq!(detail["documents"].as_array().map(Vec::len), Some(1));
    let document_id = text(&detail["documents"][0]["id"]);
    let (status, download) = send(
        Method::GET,
        &format!("/v1/applications/{zoya_application_id}/documents/{document_id}/download"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{download}");
    assert!(
        download["url"]
            .as_str()
            .expect("url")
            .contains(&document_id)
    );

    // Move Hamza's application to under_review, then reject; a decided
    // application can't be moved again, and a blank status is rejected.
    let (status, under_review) = send(
        Method::PATCH,
        &format!("/v1/applications/{hamza_application_id}/status"),
        Some(&owner),
        Some(json!({"status": "under_review", "notes": "Checking transcripts"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{under_review}");
    assert_eq!(under_review["status"], "under_review");
    let (status, bad_status) = send(
        Method::PATCH,
        &format!("/v1/applications/{hamza_application_id}/status"),
        Some(&owner),
        Some(json!({"status": ""})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_status}");
    let (status, rejected) = send(
        Method::PATCH,
        &format!("/v1/applications/{hamza_application_id}/status"),
        Some(&owner),
        Some(json!({"status": "rejected", "notes": "Missing transcripts"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["status"], "rejected");
    let (status, already_decided) = send(
        Method::PATCH,
        &format!("/v1/applications/{hamza_application_id}/status"),
        Some(&owner),
        Some(json!({"status": "under_review"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{already_decided}"
    );

    // An offer-letter template, defined before Zoya is accepted: accepting
    // should auto-issue one from it, with no separate call of its own.
    let (status, offer_letter_template) = send(
        Method::POST,
        "/v1/certificate-templates",
        Some(&owner),
        Some(json!({
            "title": "Offer of Admission for {name}", "body": "Congratulations, {name}! {organization} offers you a place.",
            "kind": "offer_letter"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{offer_letter_template}");

    // Accepting creates a real student account with a linked guardian.
    let officer = env
        .user_with_role(&host, "nida@stu.edu.pk", "Nida Aslam", "admission_officer")
        .await;
    let (status, accepted) = send(
        Method::POST,
        &format!("/v1/applications/{zoya_application_id}/accept"),
        Some(&officer),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{accepted}");
    assert_eq!(accepted["student"]["first_name"], "Zoya");
    assert_eq!(accepted["student"]["minor"], true);
    assert_eq!(
        accepted["student"]["guardians"][0]["relationship"],
        "guardian"
    );
    assert_eq!(accepted["new_guardians"][0]["username"], "ayesha.khan");
    let zoya_user_id = text(&accepted["student"]["user_id"]);
    let (status, accepted_detail) = send(
        Method::GET,
        &format!("/v1/applications/{zoya_application_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted_detail}");
    assert_eq!(accepted_detail["status"], "accepted");
    assert!(accepted_detail["student_user_id"].is_string());

    // The offer letter was auto-issued on accept, rendered with her name.
    let (status, zoya_certificates) = send(
        Method::GET,
        &format!("/v1/students/{zoya_user_id}/certificates"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{zoya_certificates}");
    let certificates = zoya_certificates.as_array().expect("array");
    assert_eq!(certificates.len(), 1, "{certificates:?}");
    assert_eq!(certificates[0]["kind"], "offer_letter");
    assert!(
        certificates[0]["rendered_title"]
            .as_str()
            .expect("rendered_title")
            .contains("Zoya"),
        "{:?}",
        certificates[0]
    );

    // An already-accepted application can't be accepted again.
    let (status, twice) = send(
        Method::POST,
        &format!("/v1/applications/{zoya_application_id}/accept"),
        Some(&officer),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{twice}");

    // A minor applicant with no guardian details can't be accepted: submit
    // then try to accept directly (mirrors direct admission's own rule).
    let mut minor_no_guardian = base.clone();
    minor_no_guardian["program_id"] = json!(grade5_id);
    minor_no_guardian["first_name"] = json!("Omar");
    minor_no_guardian["last_name"] = json!("Khan");
    minor_no_guardian["email"] = json!("omar.applicant@example.com");
    minor_no_guardian["date_of_birth"] = json!("2018-03-01");
    let (status, omar_submitted) = send(
        Method::POST,
        "/v1/public/applications",
        None,
        Some(minor_no_guardian),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{omar_submitted}");
    let omar_application_id = text(&omar_submitted["id"]);
    let (status, omar_accept) = send(
        Method::POST,
        &format!("/v1/applications/{omar_application_id}/accept"),
        Some(&officer),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{omar_accept}");

    // A teacher can review nothing: no admissions.review at all.
    let (status, _) = send(
        Method::POST,
        &format!("/v1/applications/{omar_application_id}/accept"),
        Some(&teacher),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The funnel and its per-program breakdown, tallying everything this
    // test has done so far: Hamza (BSCS, rejected), Zoya (Grade 5,
    // accepted), Basit (BSCS, rejected), Sana (BSCS, still submitted) and
    // Omar (Grade 5, still submitted -- his own accept attempt was
    // refused, not a decision).
    let (status, _) = send(Method::GET, "/v1/applications/funnel", Some(&teacher), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, funnel) = send(Method::GET, "/v1/applications/funnel", Some(&owner), None).await;
    assert_eq!(status, StatusCode::OK, "{funnel}");
    assert_eq!(funnel["total"], 5);
    assert_eq!(funnel["submitted"], 2);
    assert_eq!(funnel["under_review"], 0);
    assert_eq!(funnel["accepted"], 1);
    assert_eq!(funnel["rejected"], 2);
    assert_eq!(funnel["conversion_rate"], 0.2);

    // A program nobody has ever applied to doesn't show up at all.
    let (status, unused) = send(
        Method::POST,
        "/v1/programs",
        Some(&owner),
        Some(json!({"code": "MBA", "name": "Master of Business Administration"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{unused}");

    let (status, by_program) = send(
        Method::GET,
        "/v1/applications/funnel/by-program",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{by_program}");
    let by_program = by_program.as_array().expect("array");
    assert_eq!(by_program.len(), 2, "{by_program:?}");
    let bscs_row = by_program
        .iter()
        .find(|row| row["program_id"] == bscs_id)
        .expect("bscs row");
    assert_eq!(bscs_row["total"], 3);
    assert_eq!(bscs_row["submitted"], 1);
    assert_eq!(bscs_row["accepted"], 0);
    assert_eq!(bscs_row["rejected"], 2);
    assert_eq!(bscs_row["conversion_rate"], 0.0);
    let grade5_row = by_program
        .iter()
        .find(|row| row["program_id"] == grade5_id)
        .expect("grade5 row");
    assert_eq!(grade5_row["total"], 2);
    assert_eq!(grade5_row["submitted"], 1);
    assert_eq!(grade5_row["accepted"], 1);
    assert_eq!(grade5_row["rejected"], 0);
    assert_eq!(grade5_row["conversion_rate"], 0.5);
}
