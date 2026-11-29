//! Staff attendance (PLAN.md §6): a
//! department's head marks their own staff's attendance, sees it back
//! whether marked by them or a marked staff member's own self-service
//! read, and can never touch a staff member outside their own department
//! -- against a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn staff_attendance_is_marked_only_within_the_reviewers_own_department() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("mgs", "owner@mgs.edu.pk").await;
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

    let (status, sara) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Sara", "last_name": "Khan", "department_id": cs_id,
            "email": "sara.hod@example.com",
            "roles": [{"role": "head_of_department", "scope_type": "department", "scope_id": cs_id}]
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
            "email": "basit.hod@example.com",
            "roles": [{"role": "head_of_department", "scope_type": "department", "scope_id": math_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{basit}");
    let (status, ali) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Ali", "last_name": "Raza", "department_id": cs_id,
            "email": "ali.teacher@example.com",
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": cs_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ali}");
    let ali_user_id = text(&ali["staff"]["user_id"]);
    let ali_staff_id = text(&ali["staff"]["staff_id"]);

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
    set_password("sara.hod@example.com", &text(&sara["temporary_password"])).await;
    set_password("basit.hod@example.com", &text(&basit["temporary_password"])).await;
    set_password("ali.teacher@example.com", &text(&ali["temporary_password"])).await;

    let sara_token = env.login(&host, "sara.hod@example.com").await;
    let basit_token = env.login(&host, "basit.hod@example.com").await;
    let ali_token = env.login(&host, "ali.teacher@example.com").await;

    // Validation, before anything real is marked.
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/staff-attendance",
        Some(&sara_token),
        Some(json!({
            "session_date": "not-a-date",
            "records": [{"staff_user_id": ali_user_id, "status": "present"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "bad date");
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/staff-attendance",
        Some(&sara_token),
        Some(json!({
            "session_date": "2026-09-24",
            "records": [{"staff_user_id": ali_user_id, "status": "on-holiday"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "bad status");
    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/staff-attendance",
        Some(&sara_token),
        Some(json!({
            "session_date": "2026-09-24",
            "records": [
                {"staff_user_id": ali_user_id, "status": "present"},
                {"staff_user_id": ali_user_id, "status": "absent"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "duplicate staff");

    // Basit (Math) has no leave.manage over Ali (CS) — refused outright,
    // and nothing from Sara's later mark leaks into his own view either.
    let (status, body) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/staff-attendance",
        Some(&basit_token),
        Some(json!({
            "session_date": "2026-09-24",
            "records": [{"staff_user_id": ali_user_id, "status": "present", "note": "sneaky"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Sara (CS) marks Ali present for one date, late for another.
    let (status, marked) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/staff-attendance",
        Some(&sara_token),
        Some(json!({
            "session_date": "2026-09-24",
            "records": [{"staff_user_id": ali_user_id, "status": "present", "note": null}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    let records = marked.as_array().expect("array");
    assert_eq!(records.len(), 1);
    assert_eq!(text(&records[0]["status"]), "present");
    assert_eq!(text(&records[0]["staff_id"]), ali_staff_id);

    let (status, _) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/staff-attendance",
        Some(&sara_token),
        Some(json!({
            "session_date": "2026-09-25",
            "records": [{"staff_user_id": ali_user_id, "status": "late", "note": "Traffic"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Re-marking the same date overwrites, not duplicates.
    let (status, remarked) = call(
        lms,
        Method::PUT,
        &host,
        "/v1/staff-attendance",
        Some(&sara_token),
        Some(json!({
            "session_date": "2026-09-24",
            "records": [{"staff_user_id": ali_user_id, "status": "excused", "note": "Approved leave"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(text(&remarked[0]["status"]), "excused");

    // Sara's own department view sees Ali's mark; Basit's shows nothing
    // for the same date, the cross-department isolation this feature
    // exists to guarantee.
    let (status, sara_view) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/staff-attendance?department_id={cs_id}&date=2026-09-24"),
        Some(&sara_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sara_view.as_array().expect("array").len(), 1);
    let (status, basit_view) = call(
        lms,
        Method::GET,
        &host,
        &format!("/v1/staff-attendance?department_id={math_id}&date=2026-09-24"),
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(basit_view.as_array().expect("array").is_empty());
    // Asking without a department filter still only returns what Basit
    // himself has leave.manage over, i.e. nothing from CS.
    let (status, basit_unscoped) = call(
        lms,
        Method::GET,
        &host,
        "/v1/staff-attendance?date=2026-09-24",
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(basit_unscoped.as_array().expect("array").is_empty());

    // Ali's own self-service history shows both marked dates, most recent
    // first, regardless of who marked them.
    let (status, mine) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/staff-attendance",
        Some(&ali_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    let mine = mine.as_array().expect("array");
    assert_eq!(mine.len(), 2);
    assert_eq!(text(&mine[0]["session_date"]), "2026-09-25");
    assert_eq!(text(&mine[0]["status"]), "late");
    assert_eq!(text(&mine[1]["session_date"]), "2026-09-24");
    assert_eq!(text(&mine[1]["status"]), "excused");
}
