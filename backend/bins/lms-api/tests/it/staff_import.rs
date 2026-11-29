//! Bulk staff import from CSV against real Postgres: previews match the
//! import and use no sequence numbers, row errors are reported together and
//! roll everything back, and committed imports return temporary passwords.
//! Requires Docker.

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
        Some(dry_run) => format!("/v1/staff/import?dry_run={dry_run}"),
        None => "/v1/staff/import".to_owned(),
    };
    let request = Request::post(uri)
        .header(header::HOST, host)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "text/csv")
        .body(Body::from(csv.to_owned()))
        .expect("request");
    send(&env.lms, request).await
}

fn column(report: &Value, field: &str) -> Vec<Value> {
    report["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row["staff"][field].clone())
        .collect()
}

#[tokio::test]
async fn staff_are_imported_from_csv() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("ghs", "owner@ghs.edu.pk").await;
    let setup = |method: Method, uri: &'static str, body: Value| {
        let (host, owner, lms) = (host.clone(), owner.clone(), &env.lms);
        async move {
            let (status, response) = call(lms, method, &host, uri, Some(&owner), Some(body)).await;
            assert!(status.is_success(), "{uri}: {status} {response}");
            response
        }
    };
    setup(Method::PATCH, "/v1/organization", json!({"code": "GHS"})).await;
    let campus = setup(
        Method::POST,
        "/v1/campuses",
        json!({"code": "MAIN", "name": "Main Campus"}),
    )
    .await;
    setup(
        Method::POST,
        "/v1/departments",
        json!({"code": "SCI", "name": "Science", "campus_id": campus["id"]}),
    )
    .await;
    setup(
        Method::POST,
        "/v1/departments",
        json!({"code": "ART", "name": "Arts"}),
    )
    .await;
    setup(
        Method::PUT,
        "/v1/account-templates/staff",
        json!({
            "id_pattern": "{ORG}-{DEPT}-{SEQ:3}",
            "username_pattern": "{first}.{last}{n?}",
            "email_pattern": "{username}@ghs.edu.pk"
        }),
    )
    .await;

    let staff_csv = "\u{feff}First Name,last_name,department,job_title,roles\r\n\
                     Sara,Khan,sci,Physics teacher,teacher\r\n\
                     Sara,Khan,SCI,,teacher; registrar@campus:MAIN\r\n\
                     \"Ali, Jr.\",Raza,ART,\"Lab \"\"A\"\" assistant\",\r\n";
    let first_ids = [
        json!("GHS-SCI-001"),
        json!("GHS-SCI-002"),
        json!("GHS-ART-001"),
    ];

    // Previews show exactly what the import will create and use no numbers.
    for _ in 0..2 {
        let (status, report) = import(&env, &host, &owner, Some(true), staff_csv).await;
        assert_eq!(status, StatusCode::OK, "{report}");
        assert_eq!(report["committed"], false);
        assert_eq!(column(&report, "staff_id"), first_ids);
        assert_eq!(
            column(&report, "username"),
            [json!("sara.khan"), json!("sara.khan2"), json!("alijr.raza")]
        );
        assert_eq!(report["rows"][2]["staff"]["first_name"], "Ali, Jr.");
        assert_eq!(
            report["rows"][2]["staff"]["job_title"],
            "Lab \"A\" assistant"
        );
        assert_eq!(report["rows"][0]["temporary_password"], Value::Null);
    }
    let (status, report) = import(&env, &host, &owner, None, staff_csv).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["committed"], false, "dry run by default");

    // Row errors are reported together, and nothing is saved.
    let broken = "first_name,department,roles\n\
                  Omar,SCI,teacher\n\
                  ,SCI,\n\
                  Hina,NOPE,\n\
                  Zara,SCI,planet_ruler\n\
                  Basit,ART,teacher@campus:NOPE\n";
    let (status, report) = import(&env, &host, &owner, Some(false), broken).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["committed"], false);
    let errors: Vec<(u64, usize)> = report["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            (
                row["line"].as_u64().expect("line"),
                row["errors"].as_array().map_or(0, Vec::len),
            )
        })
        .collect();
    assert_eq!(errors, [(2, 0), (3, 1), (4, 1), (5, 1), (6, 1)], "{report}");
    assert_eq!(report["rows"][0]["temporary_password"], Value::Null);

    for unusable in ["name,department\nSara,SCI\n", "last_name\nKhan\n"] {
        let (status, _) = import(&env, &host, &owner, Some(true), unusable).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{unusable}");
    }

    // Committing creates the previewed accounts: no numbers were used above.
    let (status, report) = import(&env, &host, &owner, Some(false), staff_csv).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["committed"], true);
    assert_eq!(column(&report, "staff_id"), first_ids);
    let second = &report["rows"][1];
    let password = second["temporary_password"]
        .as_str()
        .expect("temporary password");
    assert_eq!(password.len(), 16);
    let (status, session) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "sara.khan2", "password": password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    assert_eq!(session["must_change_password"], true);
    let user_id = second["staff"]["user_id"].as_str().expect("user id");
    let (status, roles) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/users/{user_id}/roles"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(roles.as_array().map(Vec::len), Some(2));

    // Importing the same people again continues numbers and suffixes.
    let (_, report) = import(&env, &host, &owner, Some(true), staff_csv).await;
    assert_eq!(
        column(&report, "staff_id"),
        [
            json!("GHS-SCI-003"),
            json!("GHS-SCI-004"),
            json!("GHS-ART-002")
        ]
    );
    assert_eq!(
        column(&report, "username"),
        [
            json!("sara.khan3"),
            json!("sara.khan4"),
            json!("alijr.raza2")
        ]
    );

    // Permissions are checked per row; without user.manage nothing is imported.
    let admin = env
        .user_with_role(&host, "hina@ghs.edu.pk", "Hina Shah", "admin")
        .await;
    let (status, report) = import(
        &env,
        &host,
        &admin,
        Some(true),
        "first_name,department,roles\nOmar,SCI,finance_officer\nNadia,SCI,registrar\n",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(
        report["rows"][0]["errors"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        report["rows"][1]["errors"].as_array().map(Vec::len),
        Some(0)
    );
    let teacher = env
        .user_with_role(&host, "ali@ghs.edu.pk", "Ali Raza", "teacher")
        .await;
    let (status, _) = import(&env, &host, &teacher, Some(true), staff_csv).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Only the committed import is audited: once, with an entry per account.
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
    assert_eq!(
        actions.iter().filter(|a| **a == "staff.imported").count(),
        1
    );
    assert_eq!(actions.iter().filter(|a| **a == "staff.created").count(), 3);
}

#[tokio::test]
async fn a_committed_import_report_is_fetchable_later_without_its_passwords() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("rps", "owner@rps.edu.pk").await;
    let (status, _) = call(
        &env.lms,
        Method::PUT,
        &host,
        "/v1/account-templates/staff",
        Some(&owner),
        Some(json!({
            "id_pattern": "STF-{SEQ:4}",
            "username_pattern": "{first}.{last}{n?}",
            "email_pattern": "{username}@rps.edu.pk"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, report) = import(
        &env,
        &host,
        &owner,
        Some(false),
        "first_name,last_name\nBasit,Tariq\n",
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
        &format!("/v1/staff/import/{id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched["id"], report["id"]);
    assert_eq!(fetched["committed"], true);
    assert_eq!(fetched["rows"][0]["staff"], report["rows"][0]["staff"]);
    assert_eq!(
        fetched["rows"][0]["temporary_password"],
        Value::Null,
        "a persisted report never carries a password, even for a committed import: {fetched}"
    );

    // Missing, and without user.manage.
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/staff/import/00000000-0000-0000-0000-000000000000",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let teacher = env
        .user_with_role(&host, "ali@rps.edu.pk", "Ali Raza", "teacher")
        .await;
    let (status, _) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/staff/import/{id}"),
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
