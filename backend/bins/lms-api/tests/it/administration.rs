//! Organisation structure, roles and the audit log against real Postgres:
//! owners and admins manage, teachers are refused, admins cannot grant
//! permissions they lack, and every change is audited. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn actions(entries: &Value) -> Vec<String> {
    entries
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| entry["action"].as_str().expect("action").to_owned())
        .collect()
}

#[tokio::test]
async fn structure_roles_and_audit_are_managed_with_permissions() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("hps", "sara@hps.edu.pk").await;
    let lms = &env.lms;
    let get = |uri: &'static str, token: String| {
        let host = host.clone();
        async move { call(lms, Method::GET, &host, uri, Some(&token), None).await }
    };

    // The owner holds every permission.
    let (status, me) = get("/v1/me", owner.clone()).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(
        me["permissions"].as_array().map(Vec::len),
        Some(mlms_rbac::PERMISSIONS.len())
    );

    let (status, permissions) = get("/v1/permissions", owner.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        permissions
            .as_array()
            .expect("permissions")
            .iter()
            .any(|p| p["key"] == "org.structure.manage")
    );
    let (status, roles) = get("/v1/roles", owner.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let teacher_role = roles
        .as_array()
        .expect("roles")
        .iter()
        .find(|role| role["key"] == "teacher")
        .expect("teacher role seeded");
    assert_eq!(teacher_role["system"], true);
    // Seeded permissions all exist in the catalogue.
    for role in roles.as_array().expect("roles") {
        for permission in role["permissions"].as_array().expect("permissions") {
            let key = permission.as_str().expect("key");
            assert!(key == "*" || mlms_rbac::is_known(key), "{key}");
        }
    }

    // Campuses and departments.
    let (status, campus) = call(
        lms,
        Method::POST,
        &host,
        "/v1/campuses",
        Some(&owner),
        Some(json!({"code": "main", "name": "Main Campus"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{campus}");
    assert_eq!(campus["code"], "MAIN");
    let campus_id = campus["id"].as_str().expect("id").to_owned();

    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/campuses",
        Some(&owner),
        Some(json!({"code": "MAIN", "name": "Duplicate"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/campuses",
        Some(&owner),
        Some(json!({"code": "no spaces", "name": "Bad"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, department) = call(
        lms,
        Method::POST,
        &host,
        "/v1/departments",
        Some(&owner),
        Some(json!({"code": "SCI", "name": "Science", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{department}");
    let department_id = department["id"].as_str().expect("id").to_owned();

    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/departments",
        Some(&owner),
        Some(json!({"code": "ART", "name": "Arts", "campus_id": uuid::Uuid::now_v7()})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "unknown campus");

    let (status, listed) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/departments?campus_id={campus_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().map(Vec::len), Some(1));

    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/campuses/{campus_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "campus still has a department"
    );

    let (status, renamed) = call(
        lms,
        Method::PATCH,
        &host,
        &format!("/v1/departments/{department_id}"),
        Some(&owner),
        Some(json!({"code": "SCI", "name": "Natural Sciences", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["name"], "Natural Sciences");

    // Custom roles.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/roles",
        Some(&owner),
        Some(json!({"name": "Exam coordinator", "permissions": ["grade.edit", "not.real"]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, role) = call(
        lms,
        Method::POST,
        &host,
        "/v1/roles",
        Some(&owner),
        Some(json!({"name": "Exam coordinator", "permissions": ["report.view", "grade.edit", "grade.edit"]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{role}");
    assert_eq!(role["key"], "exam-coordinator");
    assert_eq!(role["permissions"], json!(["grade.edit", "report.view"]));
    let (status, _) = call(
        lms,
        Method::PATCH,
        &host,
        "/v1/roles/teacher",
        Some(&owner),
        Some(json!({"name": "Teacher", "permissions": []})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "system roles are read-only");

    // A teacher can view the structure but not change it or read the audit log.
    let teacher = env
        .user_with_role(&host, "ali@hps.edu.pk", "Ali Raza", "teacher")
        .await;
    let (status, _) = get("/v1/campuses", teacher.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/campuses",
        Some(&teacher),
        Some(json!({"code": "CITY", "name": "City Campus"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = get("/v1/audit-log", teacher.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // An admin may create roles, but only from permissions they hold.
    let admin = env
        .user_with_role(&host, "hina@hps.edu.pk", "Hina Shah", "admin")
        .await;
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/roles",
        Some(&admin),
        Some(json!({"name": "Bursar", "permissions": ["finance.manage"]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "admins lack finance.manage");
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/roles",
        Some(&admin),
        Some(json!({"name": "Records clerk", "permissions": ["user.view"]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Everything above was audited, newest first, with the actor's name.
    let (status, audit) = get("/v1/audit-log", owner.clone()).await;
    assert_eq!(status, StatusCode::OK, "{audit}");
    assert_eq!(
        actions(&audit),
        vec![
            "role.created",
            "role.created",
            "department.updated",
            "department.created",
            "campus.created"
        ]
    );
    assert_eq!(audit[0]["actor_name"], "Hina Shah");
    assert_eq!(audit[4]["actor_name"], "Owner");

    // Paging continues after the last entry of the previous page.
    let first_page_end = audit[1]["id"].as_str().expect("id");
    let (status, older) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/audit-log?limit=2&before={first_page_end}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        actions(&older),
        vec!["department.updated", "department.created"]
    );
}

#[tokio::test]
async fn staff_accounts_are_generated_from_templates() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("ghs", "owner@ghs.edu.pk").await;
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

    // Organisation code, structure and the staff template.
    let (status, organization) = send(
        Method::PATCH,
        "/v1/organization",
        &owner,
        Some(json!({"code": "ghs"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{organization}");
    assert_eq!(organization["code"], "GHS");
    let (status, campus) = send(
        Method::POST,
        "/v1/campuses",
        &owner,
        Some(json!({"code": "MAIN", "name": "Main Campus"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let campus_id = text(&campus["id"]);
    let (status, science) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "SCI", "name": "Science", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let science_id = text(&science["id"]);

    let (status, _) = send(
        Method::PUT,
        "/v1/account-templates/staff",
        &owner,
        Some(json!({"id_pattern": "{ORG}-{YYYY}", "username_pattern": "{first}.{last}{n?}"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "IDs need a sequence"
    );
    let (status, template) = send(
        Method::PUT,
        "/v1/account-templates/staff",
        &owner,
        Some(json!({
            "id_pattern": "{ORG}-{DEPT}-{YYYY}-{SEQ:4}",
            "username_pattern": "{first}.{last}{n?}",
            "email_pattern": "{username}@ghs.edu.pk"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{template}");
    let (status, templates) = send(Method::GET, "/v1/account-templates", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        templates.as_array().map(Vec::len),
        Some(3),
        "staff, student, guardian"
    );

    // Previews show the next values without using them.
    let sara = json!({"first_name": "Sara", "last_name": "Khan", "department_id": science_id});
    for _ in 0..2 {
        let (status, preview) = send(
            Method::POST,
            "/v1/account-templates/staff/preview",
            &owner,
            Some(sara.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let id = text(&preview["id"]);
        assert!(id.starts_with("GHS-SCI-") && id.ends_with("-0001"), "{id}");
        assert_eq!(preview["username"], "sara.khan");
        assert_eq!(preview["email"], "sara.khan@ghs.edu.pk");
    }

    // Accounts take the next number; a taken username gets a suffix.
    let mut first_body = sara.clone();
    first_body["job_title"] = json!("Physics teacher");
    first_body["roles"] = json!([{"role": "teacher"}]);
    let (status, first) = send(Method::POST, "/v1/staff", &owner, Some(first_body)).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let staff_id = text(&first["staff"]["staff_id"]);
    let year = staff_id.split('-').nth(2).expect("year").to_owned();
    assert_eq!(staff_id, format!("GHS-SCI-{year}-0001"));
    assert_eq!(
        first["staff"]["campus_id"], campus_id,
        "campus taken from the department"
    );
    assert_eq!(first["staff"]["username"], "sara.khan");
    assert_eq!(first["staff"]["must_change_password"], true);
    let first_user = text(&first["staff"]["user_id"]);
    let first_password = text(&first["temporary_password"]);
    assert_eq!(first_password.len(), 16);

    let (status, second) = send(Method::POST, "/v1/staff", &owner, Some(sara.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(second["staff"]["staff_id"], format!("GHS-SCI-{year}-0002"));
    assert_eq!(second["staff"]["username"], "sara.khan2");
    assert_eq!(second["staff"]["email"], "sara.khan2@ghs.edu.pk");
    let second_user = text(&second["staff"]["user_id"]);
    let second_password = text(&second["temporary_password"]);

    // A failed creation doesn't use up a number.
    let (status, _) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({"first_name": "Ali", "last_name": "Raza", "department_id": science_id, "email": "sara.khan@ghs.edu.pk"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "email already used");
    let (status, third) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({"first_name": "Ali", "last_name": "Raza", "department_id": science_id, "username": "Ali.R"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{third}");
    assert_eq!(third["staff"]["staff_id"], format!("GHS-SCI-{year}-0003"));
    assert_eq!(third["staff"]["username"], "ali.r");
    assert_eq!(third["staff"]["email"], "ali.r@ghs.edu.pk");
    let third_user = text(&third["staff"]["user_id"]);

    // The first login with a temporary password must change it.
    let (status, session) = login("sara.khan", &first_password).await;
    assert_eq!(status, StatusCode::OK, "{session}");
    assert_eq!(session["must_change_password"], true);
    let sara_token = text(&session["access_token"]);
    let (status, _) = send(Method::GET, "/v1/campuses", &sara_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let change =
        |current: &str, new: &str| json!({"current_password": current, "new_password": new});
    let (status, _) = send(
        Method::POST,
        "/v1/auth/change-password",
        &sara_token,
        Some(change(&first_password, "short")),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = send(
        Method::POST,
        "/v1/auth/change-password",
        &sara_token,
        Some(change("not the password", PASSWORD)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::POST,
        "/v1/auth/change-password",
        &sara_token,
        Some(change(&first_password, PASSWORD)),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let sara_token = env.login(&host, "sara.khan").await;
    let (status, _) = send(Method::GET, "/v1/campuses", &sara_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        Method::POST,
        "/v1/staff",
        &sara_token,
        Some(json!({"first_name": "Omar"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "teachers can't create staff");

    // Admins can't hand out or take over more access than they have.
    let admin = env
        .user_with_role(&host, "hina@ghs.edu.pk", "Hina Shah", "admin")
        .await;
    let (status, _) = send(
        Method::POST,
        "/v1/staff",
        &admin,
        Some(json!({"first_name": "Omar", "department_id": science_id, "roles": [{"role": "finance_officer"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, me) = send(Method::GET, "/v1/me", &owner, None).await;
    let owner_id = text(&me["id"]);
    let owner_status = format!("/v1/users/{owner_id}/status");
    let suspend = json!({"status": "suspended"});
    let (status, _) = send(Method::POST, &owner_status, &admin, Some(suspend.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(Method::POST, &owner_status, &owner, Some(suspend.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "not your own account");

    // Scoped role assignments; the last owner stays.
    let second_roles = format!("/v1/users/{second_user}/roles");
    let registrar = json!({"role": "registrar", "scope_type": "campus", "scope_id": campus_id});
    let (status, assignment) =
        send(Method::POST, &second_roles, &admin, Some(registrar.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let (status, _) = send(Method::POST, &second_roles, &admin, Some(registrar)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, roles) = send(Method::GET, &second_roles, &admin, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(roles.as_array().map(Vec::len), Some(1));
    let (status, _) = send(
        Method::DELETE,
        &format!("{second_roles}/{}", text(&assignment["id"])),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let owner_roles = format!("/v1/users/{owner_id}/roles");
    let (_, roles) = send(Method::GET, &owner_roles, &owner, None).await;
    let (status, _) = send(
        Method::DELETE,
        &format!("{owner_roles}/{}", text(&roles[0]["id"])),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "last owner");

    // Suspension blocks logins and existing tokens; a reset issues a new
    // temporary password.
    let second_status = format!("/v1/users/{second_user}/status");
    let (status, _) = send(Method::POST, &second_status, &admin, Some(suspend.clone())).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = login("sara.khan2", &second_password).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::POST,
        &second_status,
        &admin,
        Some(json!({"status": "active"})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, reset) = send(
        Method::POST,
        &format!("/v1/users/{second_user}/reset-password"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    let (status, _) = login("sara.khan2", &second_password).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, session) =
        login("SARA.KHAN2@ghs.edu.pk", &text(&reset["temporary_password"])).await;
    assert_eq!(status, StatusCode::OK, "{session}");
    assert_eq!(session["must_change_password"], true);

    let first_status = format!("/v1/users/{first_user}/status");
    let (status, _) = send(Method::POST, &first_status, &admin, Some(suspend.clone())).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the teacher holds permissions the admin lacks"
    );
    let (status, _) = send(Method::POST, &first_status, &owner, Some(suspend)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(Method::GET, "/v1/campuses", &sara_token, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "suspended mid-session");

    // Listing and editing staff.
    let (status, listed) = send(
        Method::GET,
        &format!("/v1/staff?department_id={science_id}"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed.as_array().map(Vec::len), Some(3));
    let (status, moved) = send(
        Method::PATCH,
        &format!("/v1/staff/{third_user}"),
        &admin,
        Some(json!({"first_name": "Ali", "last_name": "Raza", "job_title": "Lab assistant", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["department_id"], Value::Null);
    assert_eq!(
        moved["staff_id"],
        format!("GHS-SCI-{year}-0003"),
        "IDs don't change"
    );
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/departments/{science_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "staff still in the department"
    );

    // Everything is audited; temporary passwords never are.
    let (status, audit) = send(Method::GET, "/v1/audit-log?limit=200", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    let recorded = actions(&audit);
    for expected in [
        "organization.updated",
        "account_templates.updated",
        "staff.created",
        "user.password_changed",
        "role.assigned",
        "role.unassigned",
        "user.suspended",
        "user.reactivated",
        "user.password_reset",
        "staff.updated",
    ] {
        assert!(
            recorded.iter().any(|action| action == expected),
            "{expected} missing from {recorded:?}"
        );
    }
    assert!(!audit.to_string().contains(&first_password));
}
