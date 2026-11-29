//! Quizzes: question bank, quiz items, attempts and auto-grading — against
//! real Postgres, MinIO and NATS. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

/// Structure, a term, an offering and one section a test can quiz.
async fn make_section(lms: &axum::Router, host: &str, owner: &str) -> String {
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
    text(&section["id"])
}

/// Admits an adult student, enrols them in `section_id` and returns a token
/// with the temporary password already changed.
async fn enrolled_student(
    lms: &axum::Router,
    host: &str,
    owner: &str,
    first: &str,
    section_id: &str,
) -> String {
    let (status, admitted) = call(
        lms,
        Method::POST,
        host,
        "/v1/students",
        Some(owner),
        Some(json!({
            "first_name": first, "last_name": "Test", "date_of_birth": "2000-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let user_id = admitted["student"]["user_id"]
        .as_str()
        .expect("id")
        .to_owned();
    let username = admitted["student"]["username"]
        .as_str()
        .expect("username")
        .to_owned();
    let temp_password = admitted["temporary_password"]
        .as_str()
        .expect("password")
        .to_owned();

    let (status, _) = call(
        lms,
        Method::POST,
        host,
        &format!("/v1/sections/{section_id}/enrollments"),
        Some(owner),
        Some(json!({"student_user_id": user_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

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
    session["access_token"].as_str().expect("token").to_owned()
}

#[tokio::test]
async fn quizzes_are_built_taken_and_graded() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps4", "owner@gps4.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let section_id = make_section(lms, &host, &owner).await;
    let grace_token = enrolled_student(lms, &host, &owner, "Grace", &section_id).await;

    // Question bank: validation per kind.
    let questions_uri = format!("/v1/sections/{section_id}/questions");
    let (status, bad_mcq) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({"kind": "mcq", "prompt": "2 + 2?"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_mcq}");
    let (status, bad_true_false) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({"kind": "true_false", "prompt": "The sky is blue.", "correct_options": ["maybe"]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_true_false}");

    let (status, mcq) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({
            "kind": "mcq", "prompt": "2 + 2?",
            "options": [{"id": "a", "text": "3"}, {"id": "b", "text": "4"}],
            "correct_options": ["b"], "default_points": 2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{mcq}");
    let mcq_id = text(&mcq["id"]);

    let (status, multi) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({
            "kind": "multi_select", "prompt": "Which are primes?",
            "options": [{"id": "a", "text": "2"}, {"id": "b", "text": "4"}, {"id": "c", "text": "5"}],
            "correct_options": ["a", "c"], "default_points": 3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{multi}");
    let multi_id = text(&multi["id"]);

    let (status, tf) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({
            "kind": "true_false", "prompt": "Water boils at 100C at sea level.",
            "correct_options": ["true"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tf}");
    let tf_id = text(&tf["id"]);

    let (status, short) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({
            "kind": "short_answer", "prompt": "Capital of France?",
            "correct_answers": ["Paris"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{short}");
    let short_id = text(&short["id"]);

    let (status, numeric) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({
            "kind": "numeric", "prompt": "Value of g (m/s^2)?",
            "correct_number": 9.81, "numeric_tolerance": 0.05
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{numeric}");
    let numeric_id = text(&numeric["id"]);

    // A no-permission role can't manage the bank.
    let librarian = env
        .user_with_role(&host, "lib@gps4.edu.pk", "Lib", "librarian")
        .await;
    let (status, refused) = send(
        Method::POST,
        &questions_uri,
        &librarian,
        Some(json!({"kind": "short_answer", "prompt": "x?", "correct_answers": ["y"]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // The quiz itself.
    let (status, quiz) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/quizzes"),
        &owner,
        Some(json!({
            "title": "Quiz 1", "due_at": "2099-01-01T00:00:00Z",
            "time_limit_minutes": 30, "max_attempts": 2, "shuffle_questions": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quiz}");
    let quiz_id = text(&quiz["id"]);

    let (status, empty_items) = send(
        Method::PUT,
        &format!("/v1/quizzes/{quiz_id}/items"),
        &owner,
        Some(json!([])),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{empty_items}");

    let (status, items) = send(
        Method::PUT,
        &format!("/v1/quizzes/{quiz_id}/items"),
        &owner,
        Some(json!([
            {"question_id": mcq_id, "points": 2},
            {"question_id": multi_id, "points": 3},
            {"question_id": tf_id, "points": 1},
            {"question_id": short_id, "points": 1},
            {"question_id": numeric_id, "points": 1},
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{items}");
    assert_eq!(items.as_array().expect("array").len(), 5);

    // The student sees it on their dashboard, not yet attempted.
    let (status, mine) = send(Method::GET, "/v1/me/quizzes", &grace_token, None).await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    let mine = mine.as_array().expect("array");
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["attempts_used"], 0);
    assert_eq!(mine[0]["best_score"], Value::Null);

    // Start an attempt: questions in order (no shuffle), no answer key leaked.
    let (status, attempt) = send(
        Method::POST,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &grace_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{attempt}");
    let attempt_id = text(&attempt["id"]);
    let presented = attempt["questions"].as_array().expect("array");
    assert_eq!(presented.len(), 5);
    assert_eq!(presented[0]["question_id"], mcq_id);
    assert!(presented[0].get("correct_options").is_none());
    assert_eq!(presented[0]["correct"], Value::Null);

    // Resuming (not submitting) returns the same in-progress attempt.
    let (status, resumed) = send(
        Method::POST,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &grace_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{resumed}");
    assert_eq!(resumed["id"], attempt_id);

    // Submit: 2 right (mcq, true_false), 3 wrong/partial/off-tolerance.
    let (status, graded) = send(
        Method::PUT,
        &format!("/v1/attempts/{attempt_id}/submit"),
        &grace_token,
        Some(json!([
            {"question_id": mcq_id, "selected_options": ["b"]},
            {"question_id": multi_id, "selected_options": ["a"]},
            {"question_id": tf_id, "selected_options": ["true"]},
            {"question_id": short_id, "text_answer": "london"},
            {"question_id": numeric_id, "number_answer": 9.8},
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graded}");
    assert_eq!(graded["score"], 2.0 + 1.0 + 1.0, "{graded}");
    assert_eq!(graded["max_score"], 8.0);
    assert_eq!(graded["late"], false);

    // Resubmitting the same attempt is refused.
    let (status, resubmit) = send(
        Method::PUT,
        &format!("/v1/attempts/{attempt_id}/submit"),
        &grace_token,
        Some(json!([])),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{resubmit}");

    // A second attempt is allowed (max_attempts = 2); a third is not.
    let (status, second) = send(
        Method::POST,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &grace_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let second_id = text(&second["id"]);
    let (status, _) = send(
        Method::PUT,
        &format!("/v1/attempts/{second_id}/submit"),
        &grace_token,
        Some(json!([])),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, third) = send(
        Method::POST,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &grace_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{third}");

    // The dashboard now shows the best score and attempt count.
    let (status, mine) = send(Method::GET, "/v1/me/quizzes", &grace_token, None).await;
    assert_eq!(status, StatusCode::OK);
    let mine = mine.as_array().expect("array");
    assert_eq!(mine[0]["attempts_used"], 2);
    assert_eq!(mine[0]["best_score"], 4.0);

    // Staff review sees both attempts.
    let (status, attempts) = send(
        Method::GET,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{attempts}");
    assert_eq!(attempts.as_array().expect("array").len(), 2);

    // Late policy on a second, past-due, no-late-allowed quiz.
    let (status, closed_quiz) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/quizzes"),
        &owner,
        Some(json!({
            "title": "Pop quiz", "due_at": "2020-01-01T00:00:00Z", "allow_late": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{closed_quiz}");
    let closed_id = text(&closed_quiz["id"]);
    let (status, no_questions) = send(
        Method::POST,
        &format!("/v1/quizzes/{closed_id}/attempts"),
        &grace_token,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a quiz with no items refuses an attempt: {no_questions}"
    );
    let (status, closed_items) = send(
        Method::PUT,
        &format!("/v1/quizzes/{closed_id}/items"),
        &owner,
        Some(json!([{"question_id": mcq_id, "points": 1}])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{closed_items}");
    let (status, late_attempt) = send(
        Method::POST,
        &format!("/v1/quizzes/{closed_id}/attempts"),
        &grace_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{late_attempt}");
    let late_attempt_id = text(&late_attempt["id"]);
    let (status, refused) = send(
        Method::PUT,
        &format!("/v1/attempts/{late_attempt_id}/submit"),
        &grace_token,
        Some(json!([])),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // Deleting a question used in a quiz is refused; deleting the quiz
    // first, then the question, works.
    let (status, in_use) = send(
        Method::DELETE,
        &format!("/v1/questions/{mcq_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{in_use}");
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/quizzes/{closed_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn essay_and_file_upload_questions_are_manually_graded() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps5", "owner@gps5.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let text = |value: &Value| value.as_str().expect("string").to_owned();

    let section_id = make_section(lms, &host, &owner).await;
    let ivy_token = enrolled_student(lms, &host, &owner, "Ivy", &section_id).await;
    let librarian = env
        .user_with_role(&host, "lib@gps5.edu.pk", "Lib", "librarian")
        .await;

    let questions_uri = format!("/v1/sections/{section_id}/questions");
    let (status, mcq) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({
            "kind": "mcq", "prompt": "2 + 2?",
            "options": [{"id": "a", "text": "3"}, {"id": "b", "text": "4"}],
            "correct_options": ["b"], "default_points": 2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{mcq}");
    let mcq_id = text(&mcq["id"]);

    // Neither manually graded kind needs an answer key.
    let (status, essay) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(json!({"kind": "essay", "prompt": "Explain photosynthesis.", "default_points": 5})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{essay}");
    let essay_id = text(&essay["id"]);
    let (status, file_q) = send(
        Method::POST,
        &questions_uri,
        &owner,
        Some(
            json!({"kind": "file_upload", "prompt": "Upload your worksheet.", "default_points": 5}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{file_q}");
    let file_q_id = text(&file_q["id"]);

    let (status, quiz) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/quizzes"),
        &owner,
        Some(json!({"title": "Mixed quiz"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quiz}");
    let quiz_id = text(&quiz["id"]);
    let (status, _) = send(
        Method::PUT,
        &format!("/v1/quizzes/{quiz_id}/items"),
        &owner,
        Some(json!([
            {"question_id": mcq_id, "points": 2},
            {"question_id": essay_id, "points": 5},
            {"question_id": file_q_id, "points": 5},
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, attempt) = send(
        Method::POST,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &ivy_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{attempt}");
    let attempt_id = text(&attempt["id"]);

    // Grading before submission is refused (nothing to grade yet).
    let (status, refused) = send(
        Method::PATCH,
        &format!("/v1/attempts/{attempt_id}/answers/{essay_id}/grade"),
        &owner,
        Some(json!({"points_awarded": 4})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    let (status, graded) = send(
        Method::PUT,
        &format!("/v1/attempts/{attempt_id}/submit"),
        &ivy_token,
        Some(json!([
            {"question_id": mcq_id, "selected_options": ["b"]},
            {"question_id": essay_id, "text_answer": "Plants convert light into energy."},
            {
                "question_id": file_q_id, "file_name": "worksheet.pdf",
                "content_type": "application/pdf", "file_size": 2048
            },
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graded}");
    // Only the mcq auto-grades; the other two are pending review.
    assert_eq!(graded["score"], 2.0, "{graded}");
    assert_eq!(graded["max_score"], 12.0);
    let questions = graded["questions"].as_array().expect("array");
    let essay_q = questions
        .iter()
        .find(|q| q["question_id"] == essay_id)
        .expect("essay question");
    assert!(essay_q["correct"].is_null());
    assert!(essay_q["points_awarded"].is_null());
    assert_eq!(essay_q["text_answer"], "Plants convert light into energy.");
    let file_q_view = questions
        .iter()
        .find(|q| q["question_id"] == file_q_id)
        .expect("file question");
    assert!(file_q_view["points_awarded"].is_null());
    assert_eq!(file_q_view["has_file"], true);
    assert!(
        file_q_view["upload_url"].as_str().is_some(),
        "{file_q_view}"
    );

    // The attempt shows up flagged as needing manual grading.
    let (status, attempts) = send(
        Method::GET,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{attempts}");
    let attempts = attempts.as_array().expect("array");
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0]["needs_grading"], true);

    // A role with neither assessment.manage nor grade.edit can't grade or
    // download the file.
    let (status, refused) = send(
        Method::PATCH,
        &format!("/v1/attempts/{attempt_id}/answers/{essay_id}/grade"),
        &librarian,
        Some(json!({"points_awarded": 3})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = send(
        Method::GET,
        &format!("/v1/attempts/{attempt_id}/answers/{file_q_id}/download"),
        &librarian,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // An auto-graded question can't be manually (re-)graded through this endpoint.
    let (status, refused) = send(
        Method::PATCH,
        &format!("/v1/attempts/{attempt_id}/answers/{mcq_id}/grade"),
        &owner,
        Some(json!({"points_awarded": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // Out-of-range points are rejected.
    let (status, refused) = send(
        Method::PATCH,
        &format!("/v1/attempts/{attempt_id}/answers/{essay_id}/grade"),
        &owner,
        Some(json!({"points_awarded": 6})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // Grading the essay recomputes the attempt's own score.
    let (status, updated) = send(
        Method::PATCH,
        &format!("/v1/attempts/{attempt_id}/answers/{essay_id}/grade"),
        &owner,
        Some(json!({"points_awarded": 4})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["score"], 6.0, "{updated}"); // 2 (mcq) + 4 (essay) + 0 (file pending)

    // The student can download her own file; the owner (assessment.manage
    // and grade.edit both) can too.
    let (status, download) = send(
        Method::GET,
        &format!("/v1/attempts/{attempt_id}/answers/{file_q_id}/download"),
        &ivy_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{download}");
    assert!(download["url"].as_str().is_some());
    let (status, download) = send(
        Method::GET,
        &format!("/v1/attempts/{attempt_id}/answers/{file_q_id}/download"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{download}");

    // An essay answer has no file to download.
    let (status, refused) = send(
        Method::GET,
        &format!("/v1/attempts/{attempt_id}/answers/{essay_id}/download"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");

    // Grading the file finishes the score.
    let (status, done) = send(
        Method::PATCH,
        &format!("/v1/attempts/{attempt_id}/answers/{file_q_id}/grade"),
        &owner,
        Some(json!({"points_awarded": 5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["score"], 11.0, "{done}"); // 2 + 4 + 5

    let (status, attempts) = send(
        Method::GET,
        &format!("/v1/quizzes/{quiz_id}/attempts"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{attempts}");
    assert_eq!(
        attempts.as_array().expect("array")[0]["needs_grading"],
        false
    );
}
