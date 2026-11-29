//! The admin/principal dashboard summary (PLAN.md §6's own "Admin /
//! Principal" audience row): enrolment, attendance, fee collection and
//! pending leave requests, all organisation-wide -- and the same numbers
//! split by campus (PLAN.md §6's own "Multi-campus consolidated
//! reporting" bullet) -- against a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn the_summary_combines_enrolment_attendance_fees_and_pending_leave() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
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

    // Two students, both enrolled; one staff member.
    let (status, alice) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Alice", "last_name": "Test"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{alice}");
    let alice_id = text(&alice["student"]["user_id"]);
    let (status, basit) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Basit", "last_name": "Test"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{basit}");
    let basit_id = text(&basit["student"]["user_id"]);
    let basit_temp = text(&basit["temporary_password"]);

    for student_id in [&alice_id, &basit_id] {
        let (status, _) = send(
            Method::POST,
            &format!("/v1/sections/{section_id}/enrollments"),
            &owner,
            Some(json!({"student_user_id": student_id})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    let (status, staff) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({"first_name": "Sara", "last_name": "Khan", "email": "sara.khan@lgs.edu.pk"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{staff}");

    // Attendance: Alice present, Basit absent, both recent (within 30
    // days of whenever this test actually runs). Taken from the database's
    // own clock, the same one the summary's `now()::date - 30 days` window
    // uses, so a fixed date can't drift out of that window.
    let recent: String = sqlx::query_scalar("SELECT to_char(now()::date - 3, 'YYYY-MM-DD')")
        .fetch_one(&env.control)
        .await
        .expect("recent date");
    let (status, _) = send(
        Method::PUT,
        &format!("/v1/sections/{section_id}/attendance"),
        &owner,
        Some(json!({
            "session_date": recent,
            "records": [
                {"student_user_id": alice_id, "status": "present"},
                {"student_user_id": basit_id, "status": "absent"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{status}");

    // Fees: one org-wide structure, billed to both students (amount 500
    // each = 1000 invoiced), one of the two marked paid (500 collected).
    let (status, structure) = send(
        Method::POST,
        "/v1/fee-structures",
        &owner,
        Some(json!({
            "term_id": term_id, "category": "Tuition", "amount": 500, "due_on": "2026-10-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{structure}");
    let structure_id = text(&structure["id"]);
    let (status, generated) = send(
        Method::POST,
        &format!("/v1/fee-structures/{structure_id}/generate-invoices"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{generated}");
    let created = generated["created"].as_array().expect("array");
    assert_eq!(created.len(), 2, "{created:?}");
    let first_invoice_id = text(&created[0]["id"]);
    let (status, paid) = send(
        Method::POST,
        &format!("/v1/invoices/{first_invoice_id}/mark-paid"),
        &owner,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{paid}");

    // A pending leave request.
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "basit.test", "password": basit_temp})),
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
        Some(json!({"current_password": basit_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let basit_token = env.login(&host, "basit.test").await;
    let (status, request) = call(
        lms,
        Method::POST,
        &host,
        "/v1/me/leave-requests",
        Some(&basit_token),
        Some(json!({
            "starts_on": "2026-10-05", "ends_on": "2026-10-07", "reason": "Family emergency"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{request}");

    // A student without report.view is refused.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/analytics/summary",
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, summary) = send(Method::GET, "/v1/analytics/summary", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["active_students"], 2);
    assert_eq!(summary["active_staff"], 1);
    assert_eq!(summary["active_sections"], 1);
    assert_eq!(summary["avg_section_size"], 2.0);
    assert_eq!(summary["attendance_rate_30d"], 0.5, "{summary}");
    assert_eq!(summary["total_invoiced"], 1000.0);
    assert_eq!(summary["total_collected"], 500.0);
    assert_eq!(summary["fee_collection_rate"], 0.5);
    assert_eq!(summary["pending_leave_requests"], 1);

    // A second campus, added after the org-wide flow above finished (so it
    // never gets swept into that fee structure's own org-wide billing run)
    // -- its own department, course, offering, section, one student and
    // one staff member, nothing else marked against it.
    let (status, campus) = send(
        Method::POST,
        "/v1/campuses",
        &owner,
        Some(json!({"code": "ISB", "name": "Islamabad"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{campus}");
    let campus_id = text(&campus["id"]);
    let (_, isb_dept) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "ISB-CS", "name": "Computer Science (ISB)", "campus_id": campus_id})),
    )
    .await;
    let isb_dept_id = text(&isb_dept["id"]);
    let (_, isb_course) = send(
        Method::POST,
        "/v1/courses",
        &owner,
        Some(json!({"code": "ISB101", "title": "Intro", "department_id": isb_dept_id})),
    )
    .await;
    let isb_course_id = text(&isb_course["id"]);
    let (_, isb_offering) = send(
        Method::POST,
        "/v1/offerings",
        &owner,
        Some(json!({"course_id": isb_course_id, "term_id": term_id})),
    )
    .await;
    let isb_offering_id = text(&isb_offering["id"]);
    let (status, isb_section) = send(
        Method::POST,
        &format!("/v1/offerings/{isb_offering_id}/sections"),
        &owner,
        Some(json!({"code": "A", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{isb_section}");
    let isb_section_id = text(&isb_section["id"]);
    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Zara", "last_name": "Test", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_id = text(&zara["student"]["user_id"]);
    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{isb_section_id}/enrollments"),
        &owner,
        Some(json!({"student_user_id": zara_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, isb_staff) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Omar", "last_name": "Sheikh", "email": "omar.sheikh@lgs.edu.pk",
            "campus_id": campus_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{isb_staff}");

    // A student without report.view is refused here too.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/analytics/by-campus",
        Some(&basit_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, by_campus) = send(Method::GET, "/v1/analytics/by-campus", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{by_campus}");
    let rows = by_campus.as_array().expect("array");
    assert_eq!(rows.len(), 2, "{rows:?}");

    // Islamabad: just Zara and Omar, nothing else marked against it.
    let islamabad = &rows[0];
    assert_eq!(islamabad["campus_id"], campus_id);
    assert_eq!(islamabad["campus_name"], "Islamabad");
    assert_eq!(islamabad["active_students"], 1);
    assert_eq!(islamabad["active_staff"], 1);
    assert_eq!(islamabad["active_sections"], 1);
    assert_eq!(islamabad["avg_section_size"], 1.0);
    assert!(islamabad["attendance_rate_30d"].is_null(), "{islamabad}");
    assert_eq!(islamabad["total_invoiced"], 0.0);
    assert_eq!(islamabad["total_collected"], 0.0);
    assert!(islamabad["fee_collection_rate"].is_null(), "{islamabad}");
    assert_eq!(islamabad["pending_leave_requests"], 0);

    // The organisation-wide (`campus_id: null`) row reproduces the exact
    // same numbers the original org-wide `/v1/analytics/summary` call
    // above already asserted -- nothing else in that flow was ever tied
    // to a specific campus.
    let unassigned = &rows[1];
    assert!(unassigned["campus_id"].is_null(), "{unassigned}");
    assert!(unassigned["campus_name"].is_null(), "{unassigned}");
    assert_eq!(unassigned["active_students"], 2);
    assert_eq!(unassigned["active_staff"], 1);
    assert_eq!(unassigned["active_sections"], 1);
    assert_eq!(unassigned["avg_section_size"], 2.0);
    assert_eq!(unassigned["attendance_rate_30d"], 0.5);
    assert_eq!(unassigned["total_invoiced"], 1000.0);
    assert_eq!(unassigned["total_collected"], 500.0);
    assert_eq!(unassigned["fee_collection_rate"], 0.5);
    assert_eq!(unassigned["pending_leave_requests"], 1);
}
