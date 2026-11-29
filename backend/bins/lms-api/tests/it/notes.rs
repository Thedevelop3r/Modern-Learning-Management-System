//! Personal notes and bookmarks on lessons (PLAN.md §6):
//! private per-user data, so the two properties this test exists to prove
//! are (1) only someone who can view a lesson at all may take notes or
//! bookmark it, and (2) even two people who can both view the same lesson
//! never see each other's notes or can edit/delete each other's — against
//! a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn notes_and_bookmarks_are_private_to_each_viewer() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // A department, one course, a term, an offering and one section with a
    // module and a single text lesson -- the thing notes/bookmarks attach to.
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
    let (status, lesson) = send(
        Method::POST,
        &format!("/v1/modules/{module_id}/lessons"),
        &owner,
        Some(json!({"title": "Intro video", "kind": "text", "body": "Welcome!"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{lesson}");
    let lesson_id = text(&lesson["id"]);

    // Two students; only Zara is enrolled (so Omar is a clean "can't even
    // view this lesson" case, distinct from "enrolled but sees no notes").
    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Zara", "last_name": "Khan"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_id = text(&zara["student"]["user_id"]);
    let zara_temp = text(&zara["temporary_password"]);
    let (status, omar) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Omar", "last_name": "Sheikh"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{omar}");
    let omar_temp = text(&omar["temporary_password"]);

    let set_password = |username: &str, temp: &str| {
        let (host, username, temp) = (host.clone(), username.to_owned(), temp.to_owned());
        async move {
            let (status, session) = call(
                lms,
                Method::POST,
                &host,
                "/v1/auth/login",
                None,
                Some(json!({"login": username, "password": temp})),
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
                Some(json!({"current_password": temp, "new_password": common::PASSWORD})),
            )
            .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
    };
    set_password("zara.khan", &zara_temp).await;
    set_password("omar.sheikh", &omar_temp).await;
    let zara_token = env.login(&host, "zara.khan").await;
    let omar_token = env.login(&host, "omar.sheikh").await;

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": zara_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Omar isn't enrolled and has no content.manage grant: every one of
    // these endpoints is closed to him, on the lesson he can't see at all.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&omar_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&omar_token),
        Some(json!({"body": "sneaky"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/lessons/{lesson_id}/bookmark"),
        Some(&omar_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Now enrol Omar too -- he can see the lesson, but still must never see
    // or touch Zara's own notes.
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": text(&omar["student"]["user_id"])})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Validation: an empty body, a too-long one, and a negative timestamp
    // are all rejected before anything is written.
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&zara_token),
        Some(json!({"body": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&zara_token),
        Some(json!({"body": "x".repeat(4001)})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&zara_token),
        Some(json!({"body": "bad timestamp", "timestamp_seconds": -1})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Zara takes two notes, one anchored to a moment in the video.
    let (status, note_a) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&zara_token),
        Some(json!({"body": "Key formula at 0:42", "timestamp_seconds": 42})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{note_a}");
    assert_eq!(note_a["timestamp_seconds"], 42);
    let note_a_id = text(&note_a["id"]);
    let (status, note_b) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&zara_token),
        Some(json!({"body": "General thought, no timestamp"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{note_b}");
    assert!(note_b["timestamp_seconds"].is_null());

    // Omar takes his own note on the same lesson -- must never show up in
    // Zara's list, and vice versa.
    let (status, omar_note) = call(
        lms,
        Method::POST,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&omar_token),
        Some(json!({"body": "Omar's own private note"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{omar_note}");
    let omar_note_id = text(&omar_note["id"]);

    let (status, zara_notes) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let zara_notes = zara_notes.as_array().expect("array");
    assert_eq!(zara_notes.len(), 2, "{zara_notes:?}");
    // Timestamped note first (NULLS LAST), matching insertion order here.
    assert_eq!(zara_notes[0]["id"], note_a_id.as_str());
    assert_eq!(zara_notes[0]["timestamp_seconds"], 42);
    assert!(zara_notes[1]["timestamp_seconds"].is_null());
    assert!(
        zara_notes
            .iter()
            .all(|n| n["body"].as_str().expect("string") != "Omar's own private note"),
        "Zara must never see Omar's note: {zara_notes:?}"
    );

    let (status, omar_notes) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&omar_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let omar_notes = omar_notes.as_array().expect("array");
    assert_eq!(omar_notes.len(), 1, "{omar_notes:?}");
    assert_eq!(omar_notes[0]["id"], omar_note_id.as_str());

    // Omar can't edit or delete Zara's note, even though he can see the
    // same lesson -- ownership, not visibility, gates a write.
    let (status, _) = call(
        lms,
        Method::PATCH,
        &host,
        &format!("/v1/notes/{note_a_id}"),
        Some(&omar_token),
        Some(json!({"body": "hijacked"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/notes/{note_a_id}"),
        Some(&omar_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Zara edits her own timestamped note, then deletes the other one.
    let (status, edited) = call(
        lms,
        Method::PATCH,
        &host,
        &format!("/v1/notes/{note_a_id}"),
        Some(&zara_token),
        Some(json!({"body": "Key formula, corrected", "timestamp_seconds": 50})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["body"], "Key formula, corrected");
    assert_eq!(edited["timestamp_seconds"], 50);
    let note_b_id = text(&note_b["id"]);
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/notes/{note_b_id}"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, zara_notes_after) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/lessons/{lesson_id}/notes"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(zara_notes_after.as_array().expect("array").len(), 1);

    // A nonexistent lesson/note both 404, distinctly from the 403s above.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/lessons/00000000-0000-0000-0000-000000000000/notes",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        lms,
        Method::PATCH,
        &host,
        "/v1/notes/00000000-0000-0000-0000-000000000000",
        Some(&zara_token),
        Some(json!({"body": "nope"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Bookmarks: setting is idempotent, shows up in the library with the
    // right course/section/lesson labels, and unsetting is idempotent too.
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/lessons/{lesson_id}/bookmark"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        &format!("/v1/lessons/{lesson_id}/bookmark"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "setting twice is a no-op");

    let (status, zara_bookmarks) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/bookmarks",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let zara_bookmarks = zara_bookmarks.as_array().expect("array");
    assert_eq!(zara_bookmarks.len(), 1, "{zara_bookmarks:?}");
    assert_eq!(zara_bookmarks[0]["lesson_id"], lesson_id.as_str());
    assert_eq!(zara_bookmarks[0]["lesson_title"], "Intro video");
    assert_eq!(zara_bookmarks[0]["module_title"], "Week 1");
    assert_eq!(zara_bookmarks[0]["section_code"], "A");
    assert_eq!(zara_bookmarks[0]["course_code"], "CS101");
    assert_eq!(
        zara_bookmarks[0]["course_title"],
        "Programming Fundamentals"
    );

    // Omar never bookmarked anything -- his library is empty, proving
    // bookmarks are as private as notes.
    let (_, omar_bookmarks) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/bookmarks",
        Some(&omar_token),
        None,
    )
    .await;
    assert_eq!(omar_bookmarks.as_array().expect("array").len(), 0);

    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/lessons/{lesson_id}/bookmark"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        lms,
        Method::DELETE,
        &host,
        &format!("/v1/lessons/{lesson_id}/bookmark"),
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "unsetting twice is a no-op");
    let (_, zara_bookmarks_after) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/bookmarks",
        Some(&zara_token),
        None,
    )
    .await;
    assert_eq!(zara_bookmarks_after.as_array().expect("array").len(), 0);
}
