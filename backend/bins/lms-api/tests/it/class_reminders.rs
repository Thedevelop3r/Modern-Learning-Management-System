//! Class reminders (`bins/workers`' second job kind): a weekly
//! timetable period's next occurrence, computed in the organisation's own
//! timezone via Postgres's `AT TIME ZONE` (no `chrono-tz`/`jiff` dependency
//! needed — see `schedule_class_reminders`'s own doc comment), is picked up,
//! emailed and pushed to every actively-enrolled student, exactly once —
//! against a real database, see `common::TestEnv`.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use workers::Worker;

use crate::common;
use common::{PASSWORD, TestEnv, call};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// A section with one active, signed-in enrollment. Returns
/// `(section_id, student_token)`. `TestEnv::organization` fixes the
/// organisation's timezone at `Asia/Karachi` (UTC+5, no DST — chosen by the
/// shared harness, not this file), which is what every SQL `now()`
/// computation below assumes when reasoning about "today" and "soon".
async fn section_with_student(
    env: &TestEnv,
    host: &str,
    owner: &str,
    slug: &str,
) -> (String, String) {
    let send = |method: Method, uri: &str, body: Option<Value>| {
        let (host, uri, owner) = (host.to_owned(), uri.to_owned(), owner.to_owned());
        async move { call(&env.lms, method, &host, &uri, Some(&owner), body).await }
    };

    let (_, course) = send(
        Method::POST,
        "/v1/courses",
        Some(json!({"code": "CS101", "title": "Programming Fundamentals", "credit_hours": 3.0})),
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
        Some(json!({"code": "A"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{section}");
    let section_id = text(&section["id"]);

    let email = format!("zoya.khan@{slug}.example.com");
    let (status, admitted) = send(
        Method::POST,
        "/v1/students",
        Some(json!({
            "first_name": "Zoya", "last_name": "Khan", "date_of_birth": "2005-01-01",
            "email": email
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let student_id = text(&admitted["student"]["user_id"]);
    let username = text(&admitted["student"]["username"]);
    let temp_password = text(&admitted["temporary_password"]);

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        Some(json!({"student_user_id": student_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, session) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": temp_password})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let temp_token = text(&session["access_token"]);
    let (status, changed) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/auth/change-password",
        Some(&temp_token),
        Some(json!({"current_password": temp_password, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{changed}");
    let (status, session) = call(
        &env.lms,
        Method::POST,
        host,
        "/v1/auth/login",
        None,
        Some(json!({"login": username, "password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let student_token = text(&session["access_token"]);

    (section_id, student_token)
}

/// Inserts a timetable period whose next occurrence is `in_secs` from now,
/// computed live against the tenant database's own `now()` so the test
/// never depends on which real-world day or minute it happens to run —
/// `day_of_week` and `starts_at` are both derived from the same `now()`
/// snapshot within one SQL statement. Bypasses the HTTP endpoint (which only
/// accepts whole-minute `HH:MM`) since the test needs second-level
/// precision to land reliably inside a narrow scheduling window.
///
/// `timetable_periods` legitimately can't span midnight (`CHECK (ends_at >
/// starts_at)` — a real class never does either), so if the naive `now() +
/// in_secs` moment's local time-of-day falls within the 45-minute period
/// length of local midnight, `anchored` pulls the whole snapshot back an
/// hour first: `day_of_week`, `starts_at` and `ends_at` all derive from
/// that same shifted moment, so they stay mutually consistent, just on an
/// evening hour a 45-minute period can never cross out of.
async fn insert_period_soon(
    tenant_db: &sqlx::PgPool,
    section_id: &str,
    timezone: &str,
    in_secs: i64,
) -> String {
    let id = uuid::Uuid::now_v7();
    sqlx::query(
        "WITH anchored AS ( \
             SELECT CASE \
                 WHEN ((now() + make_interval(secs => $3)) AT TIME ZONE $4)::time \
                     >= '23:15:00'::time \
                 THEN (now() + make_interval(secs => $3)) - interval '1 hour' \
                 ELSE now() + make_interval(secs => $3) \
             END AS ts \
         ) \
         INSERT INTO timetable_periods (id, section_id, day_of_week, starts_at, ends_at, location) \
         SELECT \
             $1, $2, \
             extract(dow FROM anchored.ts AT TIME ZONE $4)::int, \
             (anchored.ts AT TIME ZONE $4)::time, \
             (anchored.ts AT TIME ZONE $4)::time + interval '45 minutes', \
             'Room 4' \
         FROM anchored",
    )
    .bind(id)
    .bind(uuid::Uuid::parse_str(section_id).expect("uuid"))
    .bind(in_secs as f64)
    .bind(timezone)
    .execute(tenant_db)
    .await
    .expect("insert timetable period");
    id.to_string()
}

#[tokio::test]
async fn a_class_reminder_is_scheduled_sent_once_and_survives_a_retry() {
    let env = TestEnv::start_with(|settings| {
        settings.jobs.class_reminder_lead_secs = 0;
    })
    .await;
    let (host, owner) = env
        .organization("classrem1", "owner@classrem1.edu.pk")
        .await;
    let (section_id, student_token) = section_with_student(&env, &host, &owner, "classrem1").await;
    let tenant_db = env.tenant_db(&host).await;

    // Due in 10 seconds: inside the scheduler's window (lead 0, window 5
    // minutes) but still in the future, matching `jobs.rs`'s own precedent
    // for proving the scheduling query's inequality, not just that
    // everything overdue matches.
    insert_period_soon(&tenant_db, &section_id, "Asia/Karachi", 10).await;

    // A worker-local in-memory mailer, not `env.outbox` — the shared
    // `TestEnv` router's own mailer is a separate instance, matching
    // `jobs.rs`'s own precedent for `Worker::from_settings` tests.
    let (mailer, outbox) = mlms_mail::Mailer::memory();
    let worker = Worker::from_settings(&env.settings)
        .expect("worker")
        .with_mailer(mailer);
    let processed = worker.run_once().await.expect("run_once");
    assert!(
        processed,
        "the due class occurrence's reminder should be claimed and sent"
    );

    let email = outbox
        .last_to("zoya.khan@classrem1.example.com")
        .expect("reminder email");
    assert!(email.subject.contains("CS101"), "{}", email.subject);
    assert!(email.text.contains("CS101"), "{}", email.text);
    assert!(email.text.contains("Room 4"), "{}", email.text);

    let (status, notifications) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/notifications",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{notifications}");
    let rows = notifications.as_array().expect("array");
    assert_eq!(rows.len(), 1, "{notifications}");
    assert!(
        rows[0]["title"].as_str().expect("string").contains("CS101"),
        "{notifications}"
    );

    let job_state: (String, i32) =
        sqlx::query_as("SELECT status, attempts FROM jobs WHERE kind = 'class_reminder'")
            .fetch_one(&tenant_db)
            .await
            .expect("job row");
    assert_eq!(job_state, ("succeeded".to_owned(), 1));

    // Running again must not re-send: the job already succeeded, and the
    // dedupe key (period id + this occurrence's local date) stops the
    // scheduler from enqueuing a second one even though the occurrence is
    // still technically "soon".
    let before = outbox.messages().len();
    worker.run_once().await.expect("run_once again");
    assert_eq!(outbox.messages().len(), before, "no duplicate reminder");
}

#[tokio::test]
async fn a_deleted_period_leaves_its_already_scheduled_reminder_a_harmless_no_op() {
    let env = TestEnv::start().await;
    let (host, owner) = env
        .organization("classrem2", "owner@classrem2.edu.pk")
        .await;
    let (section_id, _student_token) = section_with_student(&env, &host, &owner, "classrem2").await;
    let tenant_db = env.tenant_db(&host).await;
    let period_id = insert_period_soon(&tenant_db, &section_id, "Asia/Karachi", 10).await;

    // Enqueue the reminder directly, as the scheduler would have, then
    // delete the period before it's claimed: exercises
    // `process_class_reminder`'s "deleted since it was scheduled" path
    // specifically, not just relying on the scheduling query to have never
    // found it in the first place.
    mlms_jobs::enqueue(
        &tenant_db,
        "class_reminder",
        json!({ "period_id": period_id }),
        Some(&format!("{period_id}:dedupe")),
    )
    .await
    .expect("enqueue");

    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/timetable/{period_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let worker = Worker::from_settings(&env.settings).expect("worker");
    let processed = worker.run_once().await.expect("run_once");
    assert!(
        processed,
        "the job was claimed even though its period is gone"
    );

    let status: String = sqlx::query_scalar("SELECT status FROM jobs WHERE dedupe_key = $1")
        .bind(format!("{period_id}:dedupe"))
        .fetch_one(&tenant_db)
        .await
        .expect("job row");
    assert_eq!(
        status, "succeeded",
        "a no-op still completes the job, it doesn't retry forever"
    );
}
