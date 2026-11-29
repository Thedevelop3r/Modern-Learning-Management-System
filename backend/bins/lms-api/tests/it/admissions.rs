//! Admissions against real Postgres: programs, student accounts from the
//! student template, guardians with recorded consent for minors, and
//! guardians seeing only their own children. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

#[tokio::test]
async fn students_are_admitted_with_guardians() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let login = |login: &str, password: &str| {
        let body = json!({ "login": login, "password": password });
        let host = host.clone();
        async move { call(lms, Method::POST, &host, "/v1/auth/login", None, Some(body)).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    // Structure, programs and the student template.
    let (status, campus) = send(
        Method::POST,
        "/v1/campuses",
        &owner,
        Some(json!({"code": "LHR", "name": "Lahore"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{campus}");
    let campus_id = text(&campus["id"]);
    let (status, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{cs}");
    let cs_id = text(&cs["id"]);
    let (status, bscs) = send(
        Method::POST,
        "/v1/programs",
        &owner,
        Some(json!({"code": "bscs", "name": "BS Computer Science", "department_id": cs_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bscs}");
    assert_eq!(bscs["code"], "BSCS");
    let bscs_id = text(&bscs["id"]);
    let (status, _) = send(
        Method::POST,
        "/v1/programs",
        &owner,
        Some(json!({"code": "BSCS", "name": "Duplicate"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, grade5) = send(
        Method::POST,
        "/v1/programs",
        &owner,
        Some(json!({"code": "GR5", "name": "Grade 5"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{grade5}");
    let grade5_id = text(&grade5["id"]);

    let (status, template) = send(
        Method::PUT,
        "/v1/account-templates/student",
        &owner,
        Some(json!({
            "id_pattern": "{CAMPUS}{YY}{PROGRAM}{SEQ:5}",
            "username_pattern": "{first}.{last}{n?}"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{template}");
    let (_, templates) = send(Method::GET, "/v1/account-templates", &owner, None).await;
    assert_eq!(
        templates.as_array().map(Vec::len),
        Some(3),
        "staff, student, guardian"
    );

    // An adult student: codes come from the program's department and campus;
    // no email address is needed.
    let (status, hamza) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Hamza", "last_name": "Ali", "date_of_birth": "2000-01-31", "program_id": bscs_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{hamza}");
    let hamza_student_id = text(&hamza["student"]["student_id"]);
    assert!(
        hamza_student_id.starts_with("LHR")
            && hamza_student_id.ends_with("BSCS00001")
            && hamza_student_id.len() == "LHR26BSCS00001".len(),
        "{hamza_student_id}"
    );
    assert_eq!(hamza["student"]["email"], Value::Null);
    assert_eq!(hamza["student"]["campus_id"], campus_id);
    assert_eq!(hamza["student"]["department_id"], cs_id);
    assert_eq!(hamza["student"]["minor"], false);
    assert_eq!(hamza["student"]["guardians"], json!([]));
    let hamza_id = text(&hamza["student"]["user_id"]);
    let (status, session) = login("hamza.ali", &text(&hamza["temporary_password"])).await;
    assert_eq!(status, StatusCode::OK, "{session}");

    // Minors need a guardian whose consent is recorded.
    let zoya = json!({"first_name": "Zoya", "last_name": "Khan", "date_of_birth": "2016-05-20", "campus_id": campus_id, "program_id": grade5_id});
    let ayesha = json!({"first_name": "Ayesha", "last_name": "Khan", "email": "ayesha@example.com", "phone": "+92 300 1234567", "relationship": "Mother"});
    let mut without_consent = zoya.clone();
    without_consent["guardians"] = json!([ayesha.clone()]);
    let mut bad_date = zoya.clone();
    bad_date["date_of_birth"] = json!("2016-02-30");
    let mut future = zoya.clone();
    future["date_of_birth"] = json!("2999-01-01");
    for (body, why) in [
        (zoya.clone(), "no guardian"),
        (without_consent, "no consent"),
        (bad_date, "not a date"),
        (future, "future date"),
    ] {
        let (status, response) = send(Method::POST, "/v1/students", &owner, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{why}: {response}"
        );
    }
    let mut consented = ayesha.clone();
    consented["consent_recorded"] = json!(true);
    let mut zoya_body = zoya.clone();
    zoya_body["guardians"] = json!([consented]);
    let (status, admitted) = send(Method::POST, "/v1/students", &owner, Some(zoya_body)).await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let zoya_record = &admitted["student"];
    assert!(text(&zoya_record["student_id"]).ends_with("GR500001"));
    assert_eq!(zoya_record["minor"], true);
    assert_eq!(zoya_record["guardians"][0]["relationship"], "mother");
    assert_eq!(zoya_record["guardians"][0]["phone"], "+923001234567");
    assert!(zoya_record["guardians"][0]["consent_recorded_at"].is_string());
    assert!(text(&zoya_record["guardians"][0]["guardian_id"]).starts_with('G'));
    let zoya_id = text(&zoya_record["user_id"]);
    let zoya_password = text(&admitted["temporary_password"]);
    let new_guardian = &admitted["new_guardians"][0];
    assert_eq!(new_guardian["username"], "ayesha.khan");
    let ayesha_id = text(&new_guardian["user_id"]);
    let ayesha_password = text(&new_guardian["temporary_password"]);

    // A sibling links the same guardian, found by email.
    let (status, found) = send(
        Method::GET,
        "/v1/guardians?email=AYESHA@example.com",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found[0]["user_id"], ayesha_id);
    let (status, _) = send(Method::GET, "/v1/guardians", &owner, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, omar) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({
            "first_name": "Omar", "last_name": "Khan", "date_of_birth": "2018-03-01",
            "campus_id": campus_id, "program_id": grade5_id,
            "guardians": [{"guardian_user_id": ayesha_id, "relationship": "mother", "consent_recorded": true}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{omar}");
    assert!(text(&omar["student"]["student_id"]).ends_with("GR500002"));
    assert_eq!(omar["new_guardians"], json!([]));

    // Guardians sign in with their generated username and see only their children.
    let (status, session) = login("ayesha.khan", &ayesha_password).await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let (status, _) = send(
        Method::POST,
        "/v1/auth/change-password",
        &text(&session["access_token"]),
        Some(json!({"current_password": ayesha_password, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let ayesha_token = env.login(&host, "ayesha.khan").await;
    let (status, children) = send(Method::GET, "/v1/me/students", &ayesha_token, None).await;
    assert_eq!(status, StatusCode::OK, "{children}");
    let names: Vec<&str> = children
        .as_array()
        .expect("children")
        .iter()
        .filter_map(|child| child["first_name"].as_str())
        .collect();
    assert_eq!(names, ["Omar", "Zoya"]);
    let (status, _) = send(Method::GET, "/v1/students", &ayesha_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, me) = send(Method::GET, "/v1/me", &ayesha_token, None).await;
    assert_eq!(me["roles"], json!(["guardian"]));
    assert_eq!(me["email"], "ayesha@example.com");

    let (status, session) = login("zoya.khan", &zoya_password).await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let (_, me) = send(Method::GET, "/v1/me", &text(&session["access_token"]), None).await;
    assert_eq!(me["email"], Value::Null);
    assert_eq!(me["roles"], json!(["student"]));

    // A minor keeps at least one guardian with recorded consent.
    let zoya_guardians = format!("/v1/students/{zoya_id}/guardians");
    let unlink_ayesha = format!("{zoya_guardians}/{ayesha_id}");
    let (status, _) = send(Method::DELETE, &unlink_ayesha, &owner, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, father) = send(
        Method::POST,
        &zoya_guardians,
        &owner,
        Some(json!({"first_name": "Imran", "last_name": "Khan", "relationship": "father", "consent_recorded": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{father}");
    assert!(father["temporary_password"].is_string());
    assert_eq!(father["guardian"]["email"], Value::Null);
    let (status, _) = send(
        Method::POST,
        &zoya_guardians,
        &owner,
        Some(json!({"guardian_user_id": ayesha_id, "relationship": "mother"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "already linked");
    let (status, _) = send(Method::DELETE, &unlink_ayesha, &owner, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, detail) = send(
        Method::GET,
        &format!("/v1/students/{zoya_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["guardians"].as_array().map(Vec::len), Some(1));
    assert_eq!(detail["guardians"][0]["relationship"], "father");

    // Admission officers admit students but can't manage staff; teachers can't admit.
    let officer = env
        .user_with_role(&host, "nida@lgs.edu.pk", "Nida Aslam", "admission_officer")
        .await;
    let (status, sana) = send(
        Method::POST,
        "/v1/students",
        &officer,
        Some(json!({"first_name": "Sana", "last_name": "Iqbal", "program_id": bscs_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sana}");
    assert!(text(&sana["student"]["student_id"]).ends_with("BSCS00002"));
    let (status, listed) = send(
        Method::GET,
        &format!("/v1/students?program_id={grade5_id}"),
        &officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed.as_array().map(Vec::len), Some(2));
    let (status, _) = send(
        Method::POST,
        "/v1/staff",
        &officer,
        Some(json!({"first_name": "Omar"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let teacher = env
        .user_with_role(&host, "ali@lgs.edu.pk", "Ali Raza", "teacher")
        .await;
    let (status, _) = send(
        Method::POST,
        "/v1/students",
        &teacher,
        Some(json!({"first_name": "Basit", "program_id": bscs_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(Method::GET, "/v1/students", &teacher, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Updates keep IDs; structure with students can't be deleted.
    let (status, graduated) = send(
        Method::PATCH,
        &format!("/v1/students/{hamza_id}"),
        &owner,
        Some(json!({"first_name": "Hamza", "last_name": "Ali", "date_of_birth": "2000-01-31", "program_id": bscs_id, "status": "graduated"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graduated}");
    assert_eq!(graduated["status"], "graduated");
    assert_eq!(graduated["student_id"], hamza_student_id);
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/programs/{bscs_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/departments/{cs_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Everything is audited.
    let (_, audit) = send(Method::GET, "/v1/audit-log?limit=200", &owner, None).await;
    let actions: Vec<&str> = audit
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["action"].as_str())
        .collect();
    for expected in [
        "program.created",
        "student.admitted",
        "guardian.created",
        "guardian.linked",
        "guardian.unlinked",
        "student.updated",
    ] {
        assert!(actions.contains(&expected), "{expected} missing");
    }
}
