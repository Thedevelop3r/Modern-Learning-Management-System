//! Lesson completion tracking and prerequisites (PLAN.md §6),
//! alongside the `available_from` drip-release
//! gate `enrollment_and_content.rs`'s own test already covers) -- against
//! a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn a_lesson_stays_hidden_until_its_prerequisite_is_completed() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lcs", "owner@lcs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science"})),
    )
    .await;
    let department_id = text(&cs["id"]);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "department_id": department_id})),
    )
    .await;
    let course_id = text(&course["id"]);
    let (_, year) = send(
        Method::POST,
        "/v1/academic-years",
        &owner,
        Some(json!({
            "name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    let year_id = text(&year["id"]);
    let (_, term) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        &owner,
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term_id = text(&term["id"]);
    let (_, offering) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": course_id, "term_id": term_id})),
    )
    .await;
    let offering_id = text(&offering["id"]);
    let (status, section) = send(
        Method::POST,
        &format!("/v1/offerings/{offering_id}/sections"),
        &owner,
        Some(json!({"code": "A"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    let section_id = text(&section["id"]);

    let (status, module) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/modules"),
        &owner,
        Some(json!({"title": "Week 1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{module}");
    let module_id = text(&module["id"]);

    let (status, lesson_a) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({"title": "Intro", "kind": "text", "body": "Welcome!"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{lesson_a}");
    let lesson_a_id = text(&lesson_a["id"]);

    // A prerequisite in another section (there isn't one here -- reuse an
    // invented id) and a self-reference are both rejected before creation.
    let (status, bad_prereq) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({
            "title": "Ghost", "kind": "text", "body": "x",
            "prerequisite_lesson_id": "00000000-0000-0000-0000-000000000000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{bad_prereq}");

    let (status, lesson_b) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({
            "title": "Advanced", "kind": "text", "body": "Now the hard part",
            "prerequisite_lesson_id": lesson_a_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{lesson_b}");
    let lesson_b_id = text(&lesson_b["id"]);
    assert_eq!(lesson_b["prerequisite_lesson_id"], lesson_a_id);

    let (status, lesson_c) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({
            "title": "Expert", "kind": "text", "body": "The hardest part",
            "prerequisite_lesson_id": lesson_b_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{lesson_c}");
    let lesson_c_id = text(&lesson_c["id"]);

    // Making A require C would close the loop A -> C -> B -> A: rejected.
    let (status, cycle) = send(
        Method::PATCH,
        &format!("/v1/lessons/{lesson_a_id}"),
        &owner,
        Some(json!({
            "title": "Intro", "body": "Welcome!", "published": true,
            "prerequisite_lesson_id": lesson_c_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{cycle}");

    // A draft lesson, and one that isn't available yet by date.
    let (status, draft) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({"title": "Draft", "kind": "text", "body": "wip", "published": false})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_id = text(&draft["id"]);
    let (status, future) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({
            "title": "Later", "kind": "text", "body": "not yet",
            "available_from": "2099-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{future}");
    let future_id = text(&future["id"]);

    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Zara", "last_name": "Khan"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_temp = text(&zara["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "zara.khan", "password": zara_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": zara_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let zara_token = env.login(&host, "zara.khan").await;

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": text(&zara["student"]["user_id"])})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Before completing A: only A, the draft-hidden-anyway-list excludes
    // the draft, and B/C stay hidden entirely (their own prerequisite
    // chain isn't satisfied), same for the not-yet-available lesson.
    let content_uri = format!("/v1/sections/{section_id}/content");
    let (status, before) = send(Method::GET, &content_uri, &zara_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let lessons = before.as_array().expect("array")[0]["lessons"]
        .as_array()
        .expect("array")
        .clone();
    let ids: Vec<String> = lessons.iter().map(|l| text(&l["id"])).collect();
    assert_eq!(ids, vec![lesson_a_id.clone()], "{ids:?}");
    assert!(!ids.contains(&draft_id));
    assert!(!ids.contains(&future_id));
    assert_eq!(lessons[0]["completed"], false);

    // Completing B (or the draft, or the not-yet-available one) directly
    // by id, before A is done, is refused.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/lessons/{lesson_b_id}/complete"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/lessons/{draft_id}/complete"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // A third teacher, scoped to a different department, isn't a
    // participant of this section at all, so can't complete anything in it.
    let (_, math) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "MATH", "name": "Mathematics"})),
    )
    .await;
    let math_id = text(&math["id"]);
    let (status, outsider) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Outside", "last_name": "Teacher",
            "email": "outsider@lcs.edu.pk", "department_id": math_id,
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": math_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{outsider}");
    let outsider_temp = text(&outsider["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "outsider@lcs.edu.pk", "password": outsider_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let outsider_temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&outsider_temp_token),
        Some(json!({"current_password": outsider_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let outsider_token = env.login(&host, "outsider@lcs.edu.pk").await;
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/lessons/{lesson_a_id}/complete"),
        &outsider_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Completing A unlocks B in the list, with A now shown completed.
    let (status, _) = send(
        Method::POST,
        &format!("/v1/lessons/{lesson_a_id}/complete"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Idempotent: completing it again still just succeeds.
    let (status, _) = send(
        Method::POST,
        &format!("/v1/lessons/{lesson_a_id}/complete"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, after) = send(Method::GET, &content_uri, &zara_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let lessons = after.as_array().expect("array")[0]["lessons"]
        .as_array()
        .expect("array")
        .clone();
    let ids: Vec<String> = lessons.iter().map(|l| text(&l["id"])).collect();
    assert_eq!(
        ids,
        vec![lesson_a_id.clone(), lesson_b_id.clone()],
        "{ids:?}"
    );
    let lesson_a_row = lessons.iter().find(|l| l["id"] == lesson_a_id).expect("a");
    assert_eq!(lesson_a_row["completed"], true);
    let lesson_b_row = lessons.iter().find(|l| l["id"] == lesson_b_id).expect("b");
    assert_eq!(lesson_b_row["completed"], false);

    // B is now completable, which in turn would unlock C (not re-checked
    // here -- the same mechanism already proven for A -> B applies).
    let (status, _) = send(
        Method::POST,
        &format!("/v1/lessons/{lesson_b_id}/complete"),
        &zara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}
