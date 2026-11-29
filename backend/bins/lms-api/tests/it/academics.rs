//! Academic structure against real Postgres: years and terms, courses and
//! curricula, offerings and sections, and teachers scoped to one section.
//! Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};
use uuid::Uuid;

#[tokio::test]
async fn academic_structure_with_section_teachers() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps", "owner@gps.edu.pk").await;
    let db = env.tenant_db(&host).await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();
    let user_id = |email: &'static str| {
        let db = db.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1")
                .bind(email)
                .fetch_one(&db)
                .await
                .expect("user id")
        }
    };

    // Structure the courses sit in.
    let (_, lahore) = send(
        Method::POST,
        "/v1/campuses",
        &owner,
        Some(json!({"code": "LHR", "name": "Lahore"})),
    )
    .await;
    let lahore_id = text(&lahore["id"]);
    let (_, islamabad) = send(
        Method::POST,
        "/v1/campuses",
        &owner,
        Some(json!({"code": "ISB", "name": "Islamabad"})),
    )
    .await;
    let islamabad_id = text(&islamabad["id"]);
    let (status, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science", "campus_id": lahore_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{cs}");
    let cs_id = text(&cs["id"]);
    let (_, math) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "MATH", "name": "Mathematics"})),
    )
    .await;
    let math_id = text(&math["id"]);
    let (_, bscs) = send(
        Method::POST,
        "/v1/programs",
        &owner,
        Some(json!({"code": "BSCS", "name": "BS Computer Science", "department_id": cs_id})),
    )
    .await;
    let bscs_id = text(&bscs["id"]);

    // Academic years: validation, one current year at a time.
    for (body, expected) in [
        (
            json!({"name": "2026–27", "starts_on": "2026-08-01", "ends_on": "2026-08-01"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"name": "2026–27", "starts_on": "2026-02-30", "ends_on": "2027-06-30"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"name": " ", "starts_on": "2026-08-01", "ends_on": "2027-06-30"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (status, problem) = send(Method::POST, "/v1/academic-years", &owner, Some(body)).await;
        assert_eq!(status, expected, "{problem}");
    }
    let (status, year) = send(
        Method::POST,
        "/v1/academic-years",
        &owner,
        Some(json!({
            "name": "2026–27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{year}");
    assert_eq!(year["is_current"], true);
    assert_eq!(year["terms"], json!([]));
    let year_id = text(&year["id"]);
    let (status, _) = send(
        Method::POST,
        "/v1/academic-years",
        &owner,
        Some(json!({"name": "2026–27", "starts_on": "2027-08-01", "ends_on": "2028-06-30"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, old_year) = send(
        Method::POST,
        "/v1/academic-years",
        &owner,
        Some(json!({
            "name": "2025–26", "starts_on": "2025-08-01", "ends_on": "2026-06-30", "is_current": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{old_year}");
    let old_year_id = text(&old_year["id"]);
    // Back to the new year as current.
    let (status, year) = send(
        Method::PATCH,
        &format!("/v1/academic-years/{year_id}"),
        &owner,
        Some(json!({
            "name": "2026–27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{year}");

    // Terms stay inside the year and apart from each other.
    let terms_uri = format!("/v1/academic-years/{year_id}/terms");
    let (status, fall) = send(
        Method::POST,
        &terms_uri,
        &owner,
        Some(json!({"name": "Fall", "starts_on": "2026-08-15", "ends_on": "2026-12-20"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{fall}");
    let fall_id = text(&fall["id"]);
    let (status, spring) = send(
        Method::POST,
        &terms_uri,
        &owner,
        Some(json!({"name": "Spring", "starts_on": "2027-01-10", "ends_on": "2027-05-31"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spring}");
    for (body, expected, reason) in [
        (
            json!({"name": "Winter", "starts_on": "2026-12-01", "ends_on": "2027-01-15"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "overlaps Fall and Spring",
        ),
        (
            json!({"name": "Summer", "starts_on": "2027-06-01", "ends_on": "2027-07-31"}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "ends after the year",
        ),
        (
            json!({"name": "Fall", "starts_on": "2026-12-21", "ends_on": "2027-01-05"}),
            StatusCode::CONFLICT,
            "name taken",
        ),
    ] {
        let (status, problem) = send(Method::POST, &terms_uri, &owner, Some(body)).await;
        assert_eq!(status, expected, "{reason}: {problem}");
    }
    let (status, problem) = send(
        Method::PATCH,
        &format!("/v1/academic-years/{year_id}"),
        &owner,
        Some(json!({"name": "2026–27", "starts_on": "2026-08-01", "ends_on": "2027-03-31"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    // A term may move within its own dates without "overlapping" itself.
    let (status, fall) = send(
        Method::PATCH,
        &format!("/v1/terms/{fall_id}"),
        &owner,
        Some(json!({"name": "Fall", "starts_on": "2026-08-20", "ends_on": "2026-12-22"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fall}");
    assert_eq!(fall["starts_on"], "2026-08-20");

    let (status, years) = send(Method::GET, "/v1/academic-years", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{years}");
    let years = years.as_array().expect("years");
    assert_eq!(years.len(), 2);
    assert_eq!(years[0]["name"], "2026–27", "newest first");
    assert_eq!(years[0]["is_current"], true);
    assert_eq!(years[1]["is_current"], false);
    let names: Vec<&str> = years[0]["terms"]
        .as_array()
        .expect("terms")
        .iter()
        .map(|term| term["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, ["Fall", "Spring"]);

    // Courses and the program's curriculum.
    let (status, cs101) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "cs101", "title": "Programming Fundamentals", "department_id": cs_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{cs101}");
    assert_eq!(cs101["code"], "CS101");
    let cs101_id = text(&cs101["id"]);
    let (status, _) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS101", "title": "Duplicate"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "X1", "title": "Nowhere", "department_id": Uuid::now_v7()})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let curriculum_entry = format!("/v1/programs/{bscs_id}/courses/{cs101_id}");
    let (status, _) = send(
        Method::PUT,
        &curriculum_entry,
        &owner,
        Some(json!({"stage": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, entry) = send(
        Method::PUT,
        &curriculum_entry,
        &owner,
        Some(json!({"stage": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{entry}");
    assert_eq!(entry["required"], true);
    let (status, entry) = send(
        Method::PUT,
        &curriculum_entry,
        &owner,
        Some(json!({"stage": 2, "required": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{entry}");
    let (_, curriculum) = send(
        Method::GET,
        &format!("/v1/programs/{bscs_id}/courses"),
        &owner,
        None,
    )
    .await;
    assert_eq!(
        curriculum,
        json!([{
            "course_id": cs101_id, "code": "CS101", "title": "Programming Fundamentals",
            "stage": 2, "required": false
        }])
    );

    // Offerings and sections.
    let (status, offering) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": cs101_id, "term_id": fall_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{offering}");
    assert_eq!(offering["term_name"], "Fall");
    assert_eq!(offering["section_count"], 0);
    let offering_id = text(&offering["id"]);
    let (status, _) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": cs101_id, "term_id": fall_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": cs101_id, "term_id": Uuid::now_v7()})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let sections_uri = format!("/v1/offerings/{offering_id}/sections");
    let (status, section_a) = send(
        Method::POST,
        &sections_uri,
        &owner,
        Some(json!({"code": "a", "campus_id": lahore_id, "capacity": 40})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section_a}");
    assert_eq!(section_a["code"], "A");
    let section_a_id = text(&section_a["id"]);
    for (body, expected, reason) in [
        (json!({"code": "A"}), StatusCode::CONFLICT, "code taken"),
        (
            json!({"code": "Z", "capacity": 0}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "capacity",
        ),
        (
            json!({"code": "Z", "campus_id": islamabad_id}),
            StatusCode::UNPROCESSABLE_ENTITY,
            "CS is a Lahore department",
        ),
    ] {
        let (status, problem) = send(Method::POST, &sections_uri, &owner, Some(body)).await;
        assert_eq!(status, expected, "{reason}: {problem}");
    }
    let (status, section_b) = send(
        Method::POST,
        &sections_uri,
        &owner,
        Some(json!({"code": "B"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section_b}");
    let section_b_id = text(&section_b["id"]);
    let (_, sections) = send(Method::GET, &sections_uri, &owner, None).await;
    assert_eq!(sections.as_array().map(Vec::len), Some(2));
    let (_, offerings) = send(
        Method::GET,
        &format!("/v1/offerings?term_id={fall_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(offerings[0]["section_count"], 2);

    // A teacher of section A only.
    let teacher = env
        .user_with_role(&host, "tariq@gps.edu.pk", "Tariq Aziz", "student")
        .await;
    let teacher_id = user_id("tariq@gps.edu.pk").await;
    let roles_uri = format!("/v1/users/{teacher_id}/roles");
    for (body, reason) in [
        (
            json!({"role": "teacher", "scope_type": "section"}),
            "no scope id",
        ),
        (
            json!({"role": "teacher", "scope_type": "section", "scope_id": Uuid::now_v7()}),
            "unknown section",
        ),
    ] {
        let (status, problem) = send(Method::POST, &roles_uri, &owner, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{reason}: {problem}"
        );
    }
    let (status, assignment) = send(
        Method::POST,
        &roles_uri,
        &owner,
        Some(json!({"role": "teacher", "scope_type": "section", "scope_id": section_a_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");

    let (status, teachers) = send(
        Method::GET,
        &format!("/v1/sections/{section_a_id}/teachers"),
        &teacher,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{teachers}");
    assert_eq!(teachers[0]["display_name"], "Tariq Aziz");
    assert_eq!(teachers[0]["role"], "teacher");
    let (status, _) = send(
        Method::GET,
        &format!("/v1/sections/{section_b_id}/teachers"),
        &teacher,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "not their section");
    let (_, me) = send(Method::GET, "/v1/me", &teacher, None).await;
    assert!(
        me["permissions"]
            .as_array()
            .expect("permissions")
            .contains(&json!("grade.edit")),
        "{me}"
    );
    let (status, _) = send(
        Method::PATCH,
        &format!("/v1/sections/{section_a_id}"),
        &teacher,
        Some(json!({"code": "A", "capacity": 400})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "teachers don't manage sections"
    );

    // A head of the CS department manages CS sections but not Mathematics.
    let hod = env
        .user_with_role(&host, "hina@gps.edu.pk", "Hina Malik", "student")
        .await;
    let hod_id = user_id("hina@gps.edu.pk").await;
    let (status, _) = send(
        Method::POST,
        &format!("/v1/users/{hod_id}/roles"),
        &owner,
        Some(json!({"role": "head_of_department", "scope_type": "department", "scope_id": cs_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, section_c) = send(
        Method::POST,
        &sections_uri,
        &hod,
        Some(json!({"code": "C"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section_c}");
    let section_c_id = text(&section_c["id"]);
    let (status, _) = send(
        Method::POST,
        "/v1/courses",
        &hod,
        Some(json!({"code": "MATH101", "title": "Calculus", "department_id": math_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::POST,
        "/v1/academic-years",
        &hod,
        Some(json!({"name": "2027–28", "starts_on": "2027-08-01", "ends_on": "2028-06-30"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the calendar is organisation-wide"
    );

    // Things in use can't be deleted; deleting a section removes its roles.
    for (uri, reason) in [
        (
            format!("/v1/offerings/{offering_id}"),
            "offering has sections",
        ),
        (format!("/v1/terms/{fall_id}"), "term has an offering"),
        (format!("/v1/courses/{cs101_id}"), "course is offered"),
        (
            format!("/v1/academic-years/{year_id}"),
            "year's term has an offering",
        ),
    ] {
        let (status, problem) = send(Method::DELETE, &uri, &owner, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{reason}: {problem}");
    }
    for section in [&section_a_id, &section_b_id, &section_c_id] {
        let (status, _) = send(
            Method::DELETE,
            &format!("/v1/sections/{section}"),
            &owner,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let (_, roles) = send(Method::GET, &roles_uri, &owner, None).await;
    assert!(
        roles
            .as_array()
            .expect("roles")
            .iter()
            .all(|role| role["scope_type"] != "section"),
        "{roles}"
    );
    let (status, _) = send(
        Method::GET,
        &format!("/v1/sections/{section_a_id}/teachers"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for uri in [
        format!("/v1/offerings/{offering_id}"),
        format!("/v1/courses/{cs101_id}"),
        format!("/v1/academic-years/{old_year_id}"),
        format!("/v1/academic-years/{year_id}"),
    ] {
        let (status, problem) = send(Method::DELETE, &uri, &owner, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{uri}: {problem}");
    }
    let (_, curriculum) = send(
        Method::GET,
        &format!("/v1/programs/{bscs_id}/courses"),
        &owner,
        None,
    )
    .await;
    assert_eq!(curriculum, json!([]));

    let actions: Vec<String> = sqlx::query_scalar("SELECT DISTINCT action FROM audit_log")
        .fetch_all(&db)
        .await
        .expect("audit");
    for action in [
        "academic_year.created",
        "academic_year.updated",
        "academic_year.deleted",
        "term.created",
        "term.updated",
        "course.created",
        "course.deleted",
        "program.course_set",
        "offering.created",
        "offering.deleted",
        "section.created",
        "section.deleted",
        "role.assigned",
    ] {
        assert!(actions.iter().any(|a| a == action), "missing {action}");
    }
}

#[tokio::test]
async fn holidays_are_managed_with_permissions() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("hol", "owner@hol.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    // Empty to start.
    let (status, empty) = send(Method::GET, "/v1/holidays", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert_eq!(empty.as_array().expect("array").len(), 0);

    // Validation: a bad date, and the end before the start.
    for (body, why) in [
        (
            json!({"name": "Independence Day", "starts_on": "not-a-date", "ends_on": "2026-08-14"}),
            "invalid date",
        ),
        (
            json!({"name": "Independence Day", "starts_on": "2026-08-14", "ends_on": "2026-08-13"}),
            "end before start",
        ),
        (
            json!({"name": "", "starts_on": "2026-08-14", "ends_on": "2026-08-14"}),
            "blank name",
        ),
    ] {
        let (status, response) = send(Method::POST, "/v1/holidays", &owner, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{why}: {response}"
        );
    }

    // A single-day holiday is fine: `starts_on == ends_on`.
    let (status, independence_day) = send(
        Method::POST,
        "/v1/holidays",
        &owner,
        Some(json!({
            "name": "Independence Day", "starts_on": "2026-08-14", "ends_on": "2026-08-14",
            "recurring_yearly": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{independence_day}");
    let independence_day_id = text(&independence_day["id"]);
    assert_eq!(independence_day["recurring_yearly"], true);

    // A multi-day one, created after but sorting before it in the list.
    let (status, winter_break) = send(
        Method::POST,
        "/v1/holidays",
        &owner,
        Some(json!({
            "name": "Winter break", "starts_on": "2026-01-01", "ends_on": "2026-01-07"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{winter_break}");
    let winter_break_id = text(&winter_break["id"]);
    assert_eq!(winter_break["recurring_yearly"], false);

    let (status, list) = send(Method::GET, "/v1/holidays", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let names: Vec<String> = list
        .as_array()
        .expect("array")
        .iter()
        .map(|h| text(&h["name"]))
        .collect();
    assert_eq!(names, vec!["Winter break", "Independence Day"]);

    // Updating it round-trips.
    let (status, updated) = send(
        Method::PATCH,
        &format!("/v1/holidays/{winter_break_id}"),
        &owner,
        Some(json!({
            "name": "Winter break", "starts_on": "2026-01-01", "ends_on": "2026-01-10"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["ends_on"], "2026-01-10");

    // A teacher, with no `academics.manage`, can view but not manage.
    let (status, teacher) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Tariq", "last_name": "Aziz",
            "email": "tariq.teacher@hol.edu.pk", "roles": [{"role": "teacher"}]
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
        Some(json!({"login": "tariq.teacher@hol.edu.pk", "password": teacher_temp})),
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
        Some(json!({"current_password": teacher_temp, "new_password": common::PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let teacher_token = env.login(&host, "tariq.teacher@hol.edu.pk").await;

    let (status, viewed) = send(Method::GET, "/v1/holidays", &teacher_token, None).await;
    assert_eq!(status, StatusCode::OK, "{viewed}");
    assert_eq!(viewed.as_array().expect("array").len(), 2);

    let (status, forbidden) = send(
        Method::POST,
        "/v1/holidays",
        &teacher_token,
        Some(json!({"name": "Sneaky", "starts_on": "2026-02-01", "ends_on": "2026-02-01"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    // Deleting is real.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/holidays/{independence_day_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, after_delete) = send(Method::GET, "/v1/holidays", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{after_delete}");
    assert_eq!(after_delete.as_array().expect("array").len(), 1);

    // A missing holiday 404s.
    let (status, missing) = send(
        Method::PATCH,
        &format!("/v1/holidays/{}", Uuid::new_v4()),
        &owner,
        Some(json!({"name": "X", "starts_on": "2026-02-01", "ends_on": "2026-02-01"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
}
