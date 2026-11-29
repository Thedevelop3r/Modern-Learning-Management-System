//! Announcements: scoped to the organisation, a department, or a section,
//! with per-user read tracking and section-scoped email — against real
//! Postgres, MinIO and NATS. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};
use uuid::Uuid;

/// Structure and one section. Returns `(campus_id, department_id, section_id)`.
async fn make_section(lms: &axum::Router, host: &str, owner: &str) -> (String, String, String) {
    let send = |method: Method, uri: &str, body: Option<Value>| {
        let (host, uri, owner) = (host.to_owned(), uri.to_owned(), owner.to_owned());
        async move { call(lms, method, &host, &uri, Some(&owner), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (_, campus) = send(
        Method::POST,
        "/v1/campuses",
        Some(json!({"code": "LHR", "name": "Lahore"})),
    )
    .await;
    let campus_id = text(&campus["id"]);
    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        Some(json!({"code": "CS", "name": "Computer Science", "campus_id": campus_id})),
    )
    .await;
    let cs_id = text(&cs["id"]);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "department_id": cs_id})),
    )
    .await;
    let course_id = text(&course["id"]);
    let (_, year) = send(
        Method::POST,
        "/v1/academic-years",
        Some(json!({
            "name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    let year_id = text(&year["id"]);
    let (_, term) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term_id = text(&term["id"]);
    let (_, offering) = send(
        Method::POST,
        "/v1/offerings",
        Some(json!({"course_id": course_id, "term_id": term_id})),
    )
    .await;
    let offering_id = text(&offering["id"]);
    let (status, section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        Some(json!({"code": "A", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    (campus_id, cs_id, text(&section["id"]))
}

/// Admits a student in the given campus/department with an email address,
/// and activates their account (temporary password already changed).
/// Returns `(user_id, token)`.
async fn admit_in_department(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    first: &str,
    email: &str,
    campus_id: &str,
    department_id: &str,
) -> (String, String) {
    let (status, admitted) = call(
        lms,
        Method::POST,
        host,
        "/v1/students",
        Some(owner),
        Some(json!({
            "first_name": first, "last_name": "Test", "date_of_birth": "2000-01-01",
            "campus_id": campus_id, "department_id": department_id, "email": email
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let username = admitted["student"]["username"]
        .as_str()
        .expect("username")
        .to_owned();
    let user_id = admitted["student"]["user_id"]
        .as_str()
        .expect("id")
        .to_owned();
    let temp_password = admitted["temporary_password"]
        .as_str()
        .expect("password")
        .to_owned();

    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": temp_password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = session["access_token"].as_str().expect("token").to_owned();
    let (status, changed) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": temp_password, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{changed}");
    let (status, session) = call(
        lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let token = session["access_token"].as_str().expect("token").to_owned();
    (user_id, token)
}

#[tokio::test]
async fn announcements_are_scoped_and_read_tracked() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps5", "owner@gps5.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();
    let ids = |list: &Value| -> Vec<String> {
        list.as_array()
            .expect("array")
            .iter()
            .map(|a| text(&a["id"]))
            .collect()
    };

    let (campus_id, dept_id, section_id) = make_section(lms, &host, &owner).await;
    let (_, other_dept) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "MATH", "name": "Mathematics", "campus_id": campus_id})),
    )
    .await;
    let other_dept_id = text(&other_dept["id"]);

    let (alice_id, alice_token) = admit_in_department(
        lms,
        &host,
        &owner,
        "Alice",
        "alice@gps5.edu.pk",
        &campus_id,
        &dept_id,
    )
    .await;
    let (_, zoe_token) = admit_in_department(
        lms,
        &host,
        &owner,
        "Zoe",
        "zoe@gps5.edu.pk",
        &campus_id,
        &dept_id,
    )
    .await;
    let (_, yara_token) = admit_in_department(
        lms,
        &host,
        &owner,
        "Yara",
        "yara@gps5.edu.pk",
        &campus_id,
        &other_dept_id,
    )
    .await;

    // Only Alice is enrolled in the section (Zoe shares her department but
    // isn't in the class; Yara is in a different department entirely).
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": alice_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // A student can't post announcements anywhere.
    let (status, refused) = send(
        Method::POST,
        "/v1/announcements",
        &alice_token,
        Some(json!({"scope_type": "organization", "title": "Hi", "body": "Hi all"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Invalid scope/title/body combinations are rejected before anything
    // is written.
    let (status, mismatched) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({"scope_type": "organization", "scope_id": dept_id, "title": "x", "body": "y"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{mismatched}");
    let (status, missing_id) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({"scope_type": "section", "title": "x", "body": "y"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{missing_id}");
    let (status, blank_title) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({"scope_type": "organization", "title": "   ", "body": "y"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{blank_title}");
    let (status, unknown_dept) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({
            "scope_type": "department", "scope_id": "00000000-0000-7000-8000-000000000000",
            "title": "x", "body": "y"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{unknown_dept}");

    // Post one announcement at each scope.
    let (status, org_ann) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({"scope_type": "organization", "title": "Welcome back", "body": "Term starts Monday"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{org_ann}");
    assert_eq!(org_ann["read"], true, "the poster has read their own post");
    assert_eq!(org_ann["scope_label"], Value::Null);
    let org_id = text(&org_ann["id"]);

    let (status, dept_ann) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({
            "scope_type": "department", "scope_id": dept_id,
            "title": "CS meeting", "body": "Department meeting Friday 3pm"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dept_ann}");
    assert_eq!(dept_ann["scope_label"], "Computer Science");
    let dept_ann_id = text(&dept_ann["id"]);

    let (status, sec_ann) = send(
        Method::POST,
        "/v1/announcements",
        &owner,
        Some(json!({
            "scope_type": "section", "scope_id": section_id,
            "title": "Quiz moved", "body": "The quiz moved to Friday"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sec_ann}");
    assert_eq!(sec_ann["scope_label"], "CS101 · A");
    let sec_ann_id = text(&sec_ann["id"]);

    // Visibility: Alice (in the department and the section) sees all three;
    // Zoe (in the department only) sees the organisation and department
    // ones but not the section one; Yara (a different department) sees
    // only the organisation-wide one.
    let (_, alice_list) = send(Method::GET, "/v1/announcements", &alice_token, None).await;
    let alice_ids = ids(&alice_list);
    assert!(alice_ids.contains(&org_id));
    assert!(alice_ids.contains(&dept_ann_id));
    assert!(alice_ids.contains(&sec_ann_id));
    let find = |list: &Value, id: &str| {
        list.as_array()
            .expect("array")
            .iter()
            .find(|a| a["id"] == id)
            .cloned()
            .expect("announcement in the list")
    };
    assert_eq!(
        find(&alice_list, &dept_ann_id)["scope_label"],
        "Computer Science"
    );
    assert_eq!(find(&alice_list, &sec_ann_id)["scope_label"], "CS101 · A");

    let (_, zoe_list) = send(Method::GET, "/v1/announcements", &zoe_token, None).await;
    let zoe_ids = ids(&zoe_list);
    assert!(zoe_ids.contains(&org_id));
    assert!(zoe_ids.contains(&dept_ann_id));
    assert!(
        !zoe_ids.contains(&sec_ann_id),
        "zoe isn't enrolled in the section: {zoe_list}"
    );

    let (_, yara_list) = send(Method::GET, "/v1/announcements", &yara_token, None).await;
    let yara_ids = ids(&yara_list);
    assert!(yara_ids.contains(&org_id));
    assert!(
        !yara_ids.contains(&dept_ann_id),
        "yara is in a different department: {yara_list}"
    );
    assert!(!yara_ids.contains(&sec_ann_id));

    // Read tracking: unread until explicitly marked.
    let alice_org = alice_list
        .as_array()
        .expect("array")
        .iter()
        .find(|a| a["id"] == org_id)
        .expect("alice's view of the org announcement");
    assert_eq!(alice_org["read"], false);
    let (status, _) = send(
        Method::POST,
        &format!("/v1/announcements/{org_id}/read"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, alice_list2) = send(Method::GET, "/v1/announcements", &alice_token, None).await;
    let alice_org2 = alice_list2
        .as_array()
        .expect("array")
        .iter()
        .find(|a| a["id"] == org_id)
        .expect("alice's view of the org announcement, again");
    assert_eq!(alice_org2["read"], true);

    // Marking read something you can't see is refused, not silently ignored.
    let (status, refused_read) = send(
        Method::POST,
        &format!("/v1/announcements/{sec_ann_id}/read"),
        &yara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused_read}");

    // Email: only the section-scoped announcement emails anyone, and only
    // its actively-enrolled students (Alice, not Zoe or Yara).
    let alice_mail = env
        .outbox
        .last_to("alice@gps5.edu.pk")
        .expect("alice was emailed the section announcement");
    assert!(
        alice_mail.subject.contains("Quiz moved"),
        "{}",
        alice_mail.subject
    );
    assert!(alice_mail.text.contains("The quiz moved to Friday"));
    assert!(env.outbox.last_to("zoe@gps5.edu.pk").is_none());
    assert!(env.outbox.last_to("yara@gps5.edu.pk").is_none());

    // A role with no relevant permission can't post anywhere either.
    let librarian = env
        .user_with_role(&host, "lib@gps5.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::POST,
        "/v1/announcements",
        &librarian,
        Some(json!({"scope_type": "organization", "title": "x", "body": "y"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Deleting requires the same permission, and it's then gone for everyone.
    let (status, refused_delete) = send(
        Method::DELETE,
        &format!("/v1/announcements/{org_id}"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused_delete}");
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/announcements/{org_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, after) = send(Method::GET, "/v1/announcements", &owner, None).await;
    assert!(!ids(&after).contains(&org_id));
}

/// What a compose UI should offer: the scopes the caller actually has
/// `announcement.manage` for, not everything that exists.
#[tokio::test]
async fn postable_scopes_reflect_the_callers_grants() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps6", "owner@gps6.edu.pk").await;
    let db = env.tenant_db(&host).await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let (_, _, section_id) = make_section(lms, &host, &owner).await;

    // The owner's wildcard grant covers the organisation, the one
    // department, and the one section.
    let (status, owner_scopes) = send(
        Method::GET,
        "/v1/announcements/postable-scopes",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{owner_scopes}");
    assert_eq!(owner_scopes["organization"], true);
    assert_eq!(
        owner_scopes["departments"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(owner_scopes["departments"][0]["name"], "Computer Science");
    assert_eq!(owner_scopes["sections"].as_array().map(Vec::len), Some(1));
    assert_eq!(owner_scopes["sections"][0]["id"], section_id);
    assert_eq!(owner_scopes["sections"][0]["course_code"], "CS101");
    assert_eq!(owner_scopes["sections"][0]["section_code"], "A");

    // A teacher scoped to just this section can post there, but has no
    // organisation-wide or department-wide grant.
    let teacher = env
        .user_with_role(&host, "tariq@gps6.edu.pk", "Tariq Aziz", "student")
        .await;
    let teacher_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind("tariq@gps6.edu.pk")
        .fetch_one(&db)
        .await
        .expect("user id");
    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/users/{teacher_id}/roles"),
        &owner,
        Some(json!({"role": "teacher", "scope_type": "section", "scope_id": section_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");

    let (status, teacher_scopes) = send(
        Method::GET,
        "/v1/announcements/postable-scopes",
        &teacher,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{teacher_scopes}");
    assert_eq!(teacher_scopes["organization"], false);
    assert_eq!(teacher_scopes["departments"], json!([]));
    let teacher_sections: Vec<String> = teacher_scopes["sections"]
        .as_array()
        .expect("array")
        .iter()
        .map(|section| text(&section["id"]))
        .collect();
    assert_eq!(teacher_sections, vec![section_id]);

    // A role with no relevant permission has nowhere to post.
    let librarian = env
        .user_with_role(&host, "lib@gps6.edu.pk", "Lib", "librarian")
        .await;
    let (status, librarian_scopes) = send(
        Method::GET,
        "/v1/announcements/postable-scopes",
        &librarian,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{librarian_scopes}");
    assert_eq!(librarian_scopes["organization"], false);
    assert_eq!(librarian_scopes["departments"], json!([]));
    assert_eq!(librarian_scopes["sections"], json!([]));
}
