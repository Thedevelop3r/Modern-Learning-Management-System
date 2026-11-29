//! Exam scheduling and seating (PLAN.md §6 first two
//! clauses): a teacher with `assessment.manage` for a section schedules an
//! exam and assigns seats to actively-enrolled students only; a teacher
//! scoped to a different department can't touch it; a student sees their
//! own upcoming exam and seat -- against a real database, see
//! `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn an_exam_is_scheduled_and_seated_only_within_its_own_department() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("ips", "owner@ips.edu.pk").await;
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
    let cs_id = text(&cs["id"]);
    let (_, math) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "MATH", "name": "Mathematics"})),
    )
    .await;
    let math_id = text(&math["id"]);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "department_id": cs_id})),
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

    let (status, sara) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Sara", "last_name": "Khan", "department_id": cs_id,
            "email": "sara.teacher@example.com",
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": cs_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sara}");
    let (status, basit) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Basit", "last_name": "Sheikh", "department_id": math_id,
            "email": "basit.teacher@example.com",
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": math_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{basit}");

    let set_password = |login: &str, temp: &str| {
        let (host, login, temp) = (host.clone(), login.to_owned(), temp.to_owned());
        async move {
            let (status, session) = call(
                lms,
                Method::POST,
                &host,
                "/v1/auth/login",
                None,
                Some(json!({"login": login, "password": temp})),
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
    set_password(
        "sara.teacher@example.com",
        &text(&sara["temporary_password"]),
    )
    .await;
    set_password(
        "basit.teacher@example.com",
        &text(&basit["temporary_password"]),
    )
    .await;
    let sara_token = env.login(&host, "sara.teacher@example.com").await;
    let basit_token = env.login(&host, "basit.teacher@example.com").await;

    // Two students, both admitted and enrolled; a third stays unenrolled.
    let (status, ali) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Ali", "last_name": "Raza", "email": "ali.student@example.com"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ali}");
    let ali_user_id = text(&ali["student"]["user_id"]);
    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Zara", "last_name": "Iqbal", "email": "zara.student@example.com"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_user_id = text(&zara["student"]["user_id"]);
    let (status, outsider) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(
            json!({"first_name": "Omar", "last_name": "Sheikh", "email": "omar.student@example.com"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{outsider}");
    let outsider_user_id = text(&outsider["student"]["user_id"]);
    set_password("ali.student@example.com", &text(&ali["temporary_password"])).await;
    let ali_token = env.login(&host, "ali.student@example.com").await;

    for student_id in [&ali_user_id, &zara_user_id] {
        let (status, _) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/enrollments"),
            &owner,
            Some(json!({"student_user_id": student_id})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    // Validation before a real exam is scheduled.
    let exam_uri = format!("/v1/sections/{section_id}/exams");
    let (status, _) = send(
        Method::POST,
        &exam_uri,
        &sara_token,
        Some(json!({
            "title": "", "exam_date": "2026-12-10", "starts_at": "09:00", "ends_at": "11:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "blank title");
    let (status, _) = send(
        Method::POST,
        &exam_uri,
        &sara_token,
        Some(json!({
            "title": "Midterm", "exam_date": "not-a-date", "starts_at": "09:00", "ends_at": "11:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "bad date");
    let (status, _) = send(
        Method::POST,
        &exam_uri,
        &sara_token,
        Some(json!({
            "title": "Midterm", "exam_date": "2026-12-10", "starts_at": "11:00", "ends_at": "09:00"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "ends before starts"
    );

    // Basit (Math) can't schedule an exam for a CS section.
    let (status, body) = send(
        Method::POST,
        &exam_uri,
        &basit_token,
        Some(json!({
            "title": "Sneaky exam", "exam_date": "2026-12-10", "starts_at": "09:00", "ends_at": "11:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Sara (CS) schedules the real exam.
    let (status, exam) = send(
        Method::POST,
        &exam_uri,
        &sara_token,
        Some(json!({
            "title": "Midterm", "exam_date": "2026-12-10",
            "starts_at": "09:00", "ends_at": "11:00", "room": "Hall B"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{exam}");
    let exam_id = text(&exam["id"]);
    assert_eq!(text(&exam["room"]), "Hall B");

    let (status, exams) = send(Method::GET, &exam_uri, &sara_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(exams.as_array().expect("array").len(), 1);

    // Seating validation: a duplicate student, a duplicate seat number,
    // and an unenrolled student are all rejected.
    let seating_uri = format!("/v1/exams/{exam_id}/seating");
    let (status, _) = send(
        Method::PUT,
        &seating_uri,
        &sara_token,
        Some(json!({"assignments": [
            {"student_user_id": ali_user_id, "seat_number": "A1"},
            {"student_user_id": ali_user_id, "seat_number": "A2"}
        ]})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "duplicate student"
    );
    let (status, _) = send(
        Method::PUT,
        &seating_uri,
        &sara_token,
        Some(json!({"assignments": [
            {"student_user_id": ali_user_id, "seat_number": "A1"},
            {"student_user_id": zara_user_id, "seat_number": "A1"}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "duplicate seat");
    let (status, _) = send(
        Method::PUT,
        &seating_uri,
        &sara_token,
        Some(json!({"assignments": [
            {"student_user_id": outsider_user_id, "seat_number": "A1"}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "not enrolled");

    // Basit still can't assign seats for this section's exam.
    let (status, _) = send(
        Method::PUT,
        &seating_uri,
        &basit_token,
        Some(json!({"assignments": [
            {"student_user_id": ali_user_id, "seat_number": "Z9"}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Sara assigns both students their real seats.
    let (status, seats) = send(
        Method::PUT,
        &seating_uri,
        &sara_token,
        Some(json!({"assignments": [
            {"student_user_id": ali_user_id, "seat_number": "A1"},
            {"student_user_id": zara_user_id, "seat_number": "A2"}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{seats}");
    let seats = seats.as_array().expect("array");
    assert_eq!(seats.len(), 2);
    assert_eq!(text(&seats[0]["seat_number"]), "A1");
    assert_eq!(text(&seats[0]["display_name"]), "Ali Raza");

    // Re-seating replaces the whole chart, not appends to it.
    let (status, reseated) = send(
        Method::PUT,
        &seating_uri,
        &sara_token,
        Some(json!({"assignments": [
            {"student_user_id": ali_user_id, "seat_number": "B1"}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reseated.as_array().expect("array").len(), 1);

    let (status, seating) = send(Method::GET, &seating_uri, &sara_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seating.as_array().expect("array").len(), 1);

    // Ali's own self-service view shows the exam and his real seat; Zara
    // (no longer seated after the re-seat above) would show a null seat,
    // but this test only needs to prove Ali's own row is correct.
    let (status, my_exams) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/exams",
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{my_exams}");
    let my_exams = my_exams.as_array().expect("array");
    assert_eq!(my_exams.len(), 1);
    assert_eq!(text(&my_exams[0]["title"]), "Midterm");
    assert_eq!(text(&my_exams[0]["seat_number"]), "B1");
    assert_eq!(text(&my_exams[0]["room"]), "Hall B");
    assert_eq!(my_exams[0]["extra_minutes"], 0);
    assert_eq!(text(&my_exams[0]["effective_ends_at"]), "11:00");
}

#[tokio::test]
async fn exam_accommodations_and_moderation_notes() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("ips", "owner@ips.edu.pk").await;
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
    let cs_id = text(&cs["id"]);
    let (_, math) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "MATH", "name": "Mathematics"})),
    )
    .await;
    let math_id = text(&math["id"]);
    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "department_id": cs_id})),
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

    let (status, sara) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Sara", "last_name": "Khan", "department_id": cs_id,
            "email": "sara.teacher@example.com",
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": cs_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sara}");
    let (status, basit) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Basit", "last_name": "Sheikh", "department_id": math_id,
            "email": "basit.teacher@example.com",
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": math_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{basit}");

    let set_password = |login: &str, temp: &str| {
        let (host, login, temp) = (host.clone(), login.to_owned(), temp.to_owned());
        async move {
            let (status, session) = call(
                lms,
                Method::POST,
                &host,
                "/v1/auth/login",
                None,
                Some(json!({"login": login, "password": temp})),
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
    set_password(
        "sara.teacher@example.com",
        &text(&sara["temporary_password"]),
    )
    .await;
    set_password(
        "basit.teacher@example.com",
        &text(&basit["temporary_password"]),
    )
    .await;
    let sara_token = env.login(&host, "sara.teacher@example.com").await;
    let basit_token = env.login(&host, "basit.teacher@example.com").await;

    let (status, ali) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Ali", "last_name": "Raza", "email": "ali.student@example.com"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ali}");
    let ali_user_id = text(&ali["student"]["user_id"]);
    let (status, outsider) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(
            json!({"first_name": "Omar", "last_name": "Sheikh", "email": "omar.student@example.com"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{outsider}");
    let outsider_user_id = text(&outsider["student"]["user_id"]);
    set_password("ali.student@example.com", &text(&ali["temporary_password"])).await;
    let ali_token = env.login(&host, "ali.student@example.com").await;

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": ali_user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, exam) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/exams"),
        &sara_token,
        Some(json!({
            "title": "Final", "exam_date": "2026-12-15",
            "starts_at": "09:00", "ends_at": "11:00", "room": "Hall A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{exam}");
    let exam_id = text(&exam["id"]);

    // Accommodation validation: minutes out of range, and a student not
    // enrolled in this exam's section.
    let accommodation_uri = format!("/v1/exams/{exam_id}/accommodations/{ali_user_id}");
    let (status, _) = send(
        Method::PUT,
        &accommodation_uri,
        &sara_token,
        Some(json!({"extra_minutes": 999, "break_minutes": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "minutes too high");
    let (status, _) = send(
        Method::PUT,
        &format!("/v1/exams/{exam_id}/accommodations/{outsider_user_id}"),
        &sara_token,
        Some(json!({"extra_minutes": 15, "break_minutes": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "not enrolled");

    // Basit (Math) can't touch this CS section's exam.
    let (status, _) = send(
        Method::PUT,
        &accommodation_uri,
        &basit_token,
        Some(json!({"extra_minutes": 15, "break_minutes": 10})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::GET,
        &format!("/v1/exams/{exam_id}/accommodations"),
        &basit_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Sara sets Ali's real accommodation.
    let (status, accommodation) = send(
        Method::PUT,
        &accommodation_uri,
        &sara_token,
        Some(json!({
            "extra_minutes": 15, "break_minutes": 10, "notes": "Extended time (IEP)"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accommodation}");
    assert_eq!(accommodation["extra_minutes"], 15);
    assert_eq!(accommodation["break_minutes"], 10);
    assert_eq!(text(&accommodation["notes"]), "Extended time (IEP)");

    let (status, accommodations) = send(
        Method::GET,
        &format!("/v1/exams/{exam_id}/accommodations"),
        &sara_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let accommodations = accommodations.as_array().expect("array");
    assert_eq!(accommodations.len(), 1);
    assert_eq!(text(&accommodations[0]["display_name"]), "Ali Raza");

    // Ali's own view shows the adjusted end time.
    let (status, my_exams) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/exams",
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{my_exams}");
    let my_exams = my_exams.as_array().expect("array");
    assert_eq!(my_exams.len(), 1);
    assert_eq!(my_exams[0]["extra_minutes"], 15);
    assert_eq!(my_exams[0]["break_minutes"], 10);
    assert_eq!(text(&my_exams[0]["effective_ends_at"]), "11:15");

    // Moderation notes: a blank note is rejected; Basit can't add or list;
    // Sara adds a whole-room note and a flagged per-student one.
    let notes_uri = format!("/v1/exams/{exam_id}/moderation-notes");
    let (status, _) = send(
        Method::POST,
        &notes_uri,
        &sara_token,
        Some(json!({"note": "   "})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "blank note");
    let (status, _) = send(
        Method::POST,
        &notes_uri,
        &basit_token,
        Some(json!({"note": "Sneaky note"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(Method::GET, &notes_uri, &basit_token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, room_note) = send(
        Method::POST,
        &notes_uri,
        &sara_token,
        Some(json!({"note": "Fire drill, exam paused 10 minutes"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{room_note}");
    assert!(room_note["student_user_id"].is_null());
    assert_eq!(room_note["flagged"], false);

    let (status, flagged_note) = send(
        Method::POST,
        &notes_uri,
        &sara_token,
        Some(json!({
            "student_user_id": ali_user_id, "flagged": true,
            "note": "Left the room without permission"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{flagged_note}");
    assert_eq!(text(&flagged_note["student_display_name"]), "Ali Raza");
    assert_eq!(flagged_note["flagged"], true);

    let (status, notes) = send(Method::GET, &notes_uri, &sara_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let notes = notes.as_array().expect("array");
    assert_eq!(notes.len(), 2);
    // Newest first: the flagged per-student note was added last.
    assert_eq!(text(&notes[0]["note"]), "Left the room without permission");
    assert_eq!(
        text(&notes[1]["note"]),
        "Fire drill, exam paused 10 minutes"
    );
}
