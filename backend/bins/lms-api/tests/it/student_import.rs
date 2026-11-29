//! Bulk student admission from CSV against real Postgres: previews match the
//! import, siblings in one file share a guardian, minors still need consent,
//! row errors roll everything back, and committed imports return passwords
//! for students and new guardians. Requires Docker.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{TestEnv, call, send};
use serde_json::{Value, json};

async fn import(
    env: &TestEnv,
    host: &str,
    token: &str,
    dry_run: Option<bool>,
    csv: &str,
) -> (StatusCode, Value) {
    let uri = match dry_run {
        Some(dry_run) => format!("/v1/students/import?dry_run={dry_run}"),
        None => "/v1/students/import".to_owned(),
    };
    let request = Request::post(uri)
        .header(header::HOST, host)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "text/csv")
        .body(Body::from(csv.to_owned()))
        .expect("request");
    send(&env.lms, request).await
}

fn rows(report: &Value) -> &Vec<Value> {
    report["rows"].as_array().expect("rows")
}

fn student_ids(report: &Value) -> Vec<String> {
    rows(report)
        .iter()
        .map(|row| {
            row["student"]["student_id"]
                .as_str()
                .unwrap_or("-")
                .to_owned()
        })
        .collect()
}

fn new_guardian_counts(report: &Value) -> Vec<usize> {
    rows(report)
        .iter()
        .map(|row| row["new_guardians"].as_array().map_or(0, Vec::len))
        .collect()
}

#[tokio::test]
async fn students_are_imported_from_csv() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let setup = |method: Method, uri: &'static str, body: Value| {
        let (host, owner, lms) = (host.clone(), owner.clone(), &env.lms);
        async move {
            let (status, response) = call(lms, method, &host, uri, Some(&owner), Some(body)).await;
            assert!(status.is_success(), "{uri}: {status} {response}");
            response
        }
    };
    setup(
        Method::POST,
        "/v1/campuses",
        json!({"code": "LHR", "name": "Lahore"}),
    )
    .await;
    setup(
        Method::POST,
        "/v1/programs",
        json!({"code": "GR5", "name": "Grade 5"}),
    )
    .await;
    setup(
        Method::PUT,
        "/v1/account-templates/student",
        json!({"id_pattern": "{CAMPUS}{PROGRAM}-{SEQ:3}", "username_pattern": "{first}.{last}{n?}"}),
    )
    .await;

    // Zoya has two new guardians; her brother Omar, a later row, links their
    // mother by email; Hamza is an adult without guardians.
    let family_csv = "first_name,last_name,date_of_birth,campus,program,\
                      guardian_first_name,guardian_last_name,guardian_email,guardian_phone,guardian_relationship,guardian_consent,\
                      guardian2_first_name,guardian2_relationship,guardian2_consent\n\
                      Zoya,Khan,2016-05-20,lhr,gr5,Ayesha,Khan,ayesha@example.com,+92 300 1234567,mother,yes,Imran,father,no\n\
                      Omar,Khan,2018-03-01,LHR,GR5,Ayesha,Khan,AYESHA@example.com,,mother,yes,,,\n\
                      Hamza,Ali,2000-01-31,LHR,GR5,,,,,,,,,\n";
    let first_ids = ["LHRGR5-001", "LHRGR5-002", "LHRGR5-003"];

    // Previews show exactly what the import will create and use no numbers.
    for _ in 0..2 {
        let (status, report) = import(&env, &host, &owner, Some(true), family_csv).await;
        assert_eq!(status, StatusCode::OK, "{report}");
        assert_eq!(report["committed"], false);
        assert_eq!(student_ids(&report), first_ids, "{report}");
        assert_eq!(new_guardian_counts(&report), [2, 0, 0]);
        let ayesha = &rows(&report)[0]["new_guardians"][0];
        assert_eq!(ayesha["username"], "ayesha.khan");
        assert_eq!(ayesha["temporary_password"], Value::Null);
        assert_eq!(
            rows(&report)[1]["student"]["guardians"][0]["user_id"],
            ayesha["user_id"],
            "the sibling links the guardian created by the first row"
        );
        assert_eq!(rows(&report)[0]["student"]["minor"], true);
        assert_eq!(rows(&report)[0]["temporary_password"], Value::Null);
    }
    let (_, report) = import(&env, &host, &owner, None, family_csv).await;
    assert_eq!(report["committed"], false, "dry run by default");

    // Row errors are reported together, and nothing is saved.
    let broken = "first_name,date_of_birth,campus,program,guardian_first_name,guardian_relationship,guardian_consent\n\
                  Child,2016-01-01,LHR,GR5,,,\n\
                  Kid,2015-01-01,LHR,GR5,Sara,mother,maybe\n\
                  Teen,2012-02-30,LHR,GR5,Sara,mother,yes\n\
                  Adult,,NOPE,GR5,,,\n\
                  Fine,,LHR,GR5,,,\n";
    let (status, report) = import(&env, &host, &owner, Some(false), broken).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["committed"], false);
    let errors: Vec<(u64, usize)> = rows(&report)
        .iter()
        .map(|row| {
            (
                row["line"].as_u64().expect("line"),
                row["errors"].as_array().map_or(0, Vec::len),
            )
        })
        .collect();
    assert_eq!(errors, [(2, 1), (3, 1), (4, 1), (5, 1), (6, 0)], "{report}");
    assert_eq!(rows(&report)[4]["temporary_password"], Value::Null);
    for unusable in ["last_name\nKhan\n", "first_name,class\nZoya,5\n"] {
        let (status, _) = import(&env, &host, &owner, Some(true), unusable).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{unusable}");
    }

    // Committing admits the previewed students with their guardians.
    let (status, report) = import(&env, &host, &owner, Some(false), family_csv).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["committed"], true);
    assert_eq!(student_ids(&report), first_ids);
    let zoya_password = rows(&report)[0]["temporary_password"]
        .as_str()
        .expect("student password");
    assert_eq!(zoya_password.len(), 16);
    let ayesha_password = rows(&report)[0]["new_guardians"][0]["temporary_password"]
        .as_str()
        .expect("guardian password");
    for (login, password) in [
        ("zoya.khan", zoya_password),
        ("ayesha.khan", ayesha_password),
    ] {
        let (status, session) = call(
            &env.lms,
            Method::POST,
            &host,
            "/v1/auth/login",
            None,
            Some(json!({"login": login, "password": password})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{login}: {session}");
    }
    let omar_id = rows(&report)[1]["student"]["user_id"].as_str().expect("id");
    let (_, omar) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/students/{omar_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(omar["guardians"].as_array().map(Vec::len), Some(1));
    assert_eq!(omar["guardians"][0]["username"], "ayesha.khan");

    // Importing again links the saved mother by email; the father has no
    // email or phone to match, so he is created again with a suffix. He has
    // no last name, so `{first}.{last}{n?}` gives `imran`, then `imran2`.
    let (_, report) = import(&env, &host, &owner, Some(true), family_csv).await;
    assert_eq!(
        student_ids(&report),
        ["LHRGR5-004", "LHRGR5-005", "LHRGR5-006"]
    );
    assert_eq!(new_guardian_counts(&report), [1, 0, 0]);
    assert_eq!(rows(&report)[0]["new_guardians"][0]["username"], "imran2");

    // Without student.admit nothing is imported.
    let teacher = env
        .user_with_role(&host, "ali@lgs.edu.pk", "Ali Raza", "teacher")
        .await;
    let (status, _) = import(&env, &host, &teacher, Some(true), family_csv).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Only the committed import is audited: once, with an entry per student.
    let (_, audit) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/audit-log?limit=200",
        Some(&owner),
        None,
    )
    .await;
    let actions: Vec<&str> = audit
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["action"].as_str())
        .collect();
    let count = |action: &str| actions.iter().filter(|a| **a == action).count();
    assert_eq!(count("students.imported"), 1);
    assert_eq!(count("student.admitted"), 3);
    assert_eq!(count("guardian.created"), 2);
}

#[tokio::test]
async fn a_committed_import_report_is_fetchable_later_without_its_passwords() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("nps", "owner@nps.edu.pk").await;

    let (status, report) = import(
        &env,
        &host,
        &owner,
        Some(false),
        "first_name,last_name\nSaad,Iqbal\n",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["committed"], true);
    let id = report["id"].as_str().expect("id");
    assert!(
        report["rows"][0]["temporary_password"].is_string(),
        "the original response still shows the password once: {report}"
    );

    let (status, fetched) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/students/import/{id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched["id"], report["id"]);
    assert_eq!(fetched["committed"], true);
    assert_eq!(fetched["rows"][0]["student"], report["rows"][0]["student"]);
    assert_eq!(
        fetched["rows"][0]["temporary_password"],
        Value::Null,
        "a persisted report never carries a password, even for a committed import: {fetched}"
    );

    // Missing, and without student.admit.
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/students/import/00000000-0000-0000-0000-000000000000",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let teacher = env
        .user_with_role(&host, "ali@nps.edu.pk", "Ali Raza", "teacher")
        .await;
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/students/import/{id}"),
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
