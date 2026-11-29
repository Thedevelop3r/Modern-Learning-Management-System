//! `mlms-jobs`' queue mechanics and `workers`' one job kind
//! (assignment due-date reminders), both against a real database — see
//! `common::TestEnv` for how that's possible with no Docker.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::Row;
use workers::Worker;

use crate::common;
use common::{TestEnv, call};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// A section with one active enrollment and one published, undated
/// assignment, plus the student's own email (for the outbox assertion).
/// The student never needs to sign in for any of this file's tests — the
/// worker looks them up by user id, not by session — so unlike other e2e
/// files' fixtures, this one skips the temporary-password login/change
/// dance entirely. `due_at` is left for the caller to set directly against
/// the tenant database — HTTP only accepts an absolute timestamp, and a
/// relative "make this due in 30 seconds" is far easier to express in SQL
/// (`now() + interval …`) than by formatting one from Rust.
async fn section_with_assignment(
    env: &TestEnv,
    host: &str,
    owner: &str,
) -> (String, String, String) {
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

    let (status, admitted) = send(
        Method::POST,
        "/v1/students",
        Some(json!({
            "first_name": "Zoya", "last_name": "Khan", "date_of_birth": "2005-01-01",
            "email": "zoya.khan@example.com"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");
    let student_email = text(&admitted["student"]["email"]);

    let (status, _) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/enrollments"),
        Some(json!({"student_user_id": admitted["student"]["user_id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, assignment) = send(
        Method::POST,
        &format!("/v1/sections/{section_id}/assignments"),
        Some(json!({"title": "Essay 1", "max_points": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{assignment}");
    let assignment_id = text(&assignment["id"]);

    (section_id, assignment_id, student_email)
}

#[tokio::test]
async fn assignment_due_reminders_are_scheduled_sent_once_and_survive_a_retry() {
    let env = TestEnv::start_with(|settings| {
        // This test checks scheduling, not delivery timing, so no delay to
        // wait out: an assignment becomes "due soon" the instant
        // it's within the scheduling window at all.
        settings.jobs.assignment_reminder_lead_secs = 0;
    })
    .await;
    let (host, owner) = env.organization("jobs1", "owner@jobs1.edu.pk").await;
    let (_section_id, assignment_id, student_email) =
        section_with_assignment(&env, &host, &owner).await;
    let tenant_db = env.tenant_db(&host).await;

    // Due in 30 seconds: inside the scheduler's window (lead 0, window 5
    // minutes) but still in the future, so this proves the *scheduling*
    // query's inequality is right, not just that everything overdue matches.
    sqlx::query("UPDATE assignments SET due_at = now() + interval '30 seconds' WHERE id = $1")
        .bind(uuid::Uuid::parse_str(&assignment_id).expect("uuid"))
        .execute(&tenant_db)
        .await
        .expect("set due_at");

    let (mailer, outbox) = mlms_mail::Mailer::memory();
    let worker = Worker::from_settings(&env.settings)
        .expect("worker")
        .with_mailer(mailer);

    let processed = worker.run_once().await.expect("run_once");
    assert!(
        processed,
        "the due assignment's reminder should be claimed and sent"
    );

    let email = outbox.last_to(&student_email).expect("reminder email");
    assert!(email.subject.contains("Essay 1"), "{}", email.subject);
    assert!(email.text.contains("Essay 1"), "{}", email.text);

    let job_state: (String, i32) =
        sqlx::query_as("SELECT status, attempts FROM jobs WHERE kind = 'assignment_due_reminder'")
            .fetch_one(&tenant_db)
            .await
            .expect("job row");
    assert_eq!(job_state, ("succeeded".to_owned(), 1));

    // Running again must not re-send: the job already succeeded, and the
    // dedupe key stops the scheduler from enqueuing a second one even
    // though the assignment is still "due soon".
    outbox_len_unchanged(&worker, &outbox).await;
}

async fn outbox_len_unchanged(worker: &Worker, outbox: &mlms_mail::Outbox) {
    let before = outbox.messages().len();
    worker.run_once().await.expect("run_once again");
    assert_eq!(outbox.messages().len(), before, "no duplicate reminder");
}

#[tokio::test]
async fn a_deleted_assignment_leaves_its_already_scheduled_reminder_a_harmless_no_op() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("jobs2", "owner@jobs2.edu.pk").await;
    let (_section_id, assignment_id, _student_email) =
        section_with_assignment(&env, &host, &owner).await;
    let tenant_db = env.tenant_db(&host).await;

    // Enqueue the reminder directly, as the scheduler would have, then
    // delete the assignment before it's claimed: exercises
    // `process_assignment_reminder`'s "deleted since it was scheduled"
    // path specifically, not just relying on the scheduling query to have
    // never found it in the first place.
    mlms_jobs::enqueue(
        &tenant_db,
        "assignment_due_reminder",
        json!({ "assignment_id": assignment_id }),
        Some(&assignment_id),
    )
    .await
    .expect("enqueue");

    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/assignments/{assignment_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let worker = Worker::from_settings(&env.settings).expect("worker");
    let processed = worker.run_once().await.expect("run_once");
    assert!(
        processed,
        "the job was claimed even though its assignment is gone"
    );

    let status: String = sqlx::query_scalar("SELECT status FROM jobs WHERE dedupe_key = $1")
        .bind(&assignment_id)
        .fetch_one(&tenant_db)
        .await
        .expect("job row");
    assert_eq!(
        status, "succeeded",
        "a no-op still completes the job, it doesn't retry forever"
    );
}

#[tokio::test]
async fn the_job_queue_claims_completes_and_backs_off_failures() {
    let env = TestEnv::start().await;
    let (host, _owner) = env.organization("jobs3", "owner@jobs3.edu.pk").await;
    let pool = env.tenant_db(&host).await;

    // A second enqueue with the same dedupe key is a no-op, not a duplicate.
    assert!(
        mlms_jobs::enqueue(&pool, "probe", json!({"n": 1}), Some("dedupe-a"))
            .await
            .expect("enqueue")
    );
    assert!(
        !mlms_jobs::enqueue(&pool, "probe", json!({"n": 2}), Some("dedupe-a"))
            .await
            .expect("enqueue again")
    );

    // Claiming a different kind finds nothing.
    assert!(
        mlms_jobs::claim_next(&pool, "some-other-kind")
            .await
            .expect("claim")
            .is_none()
    );

    let job = mlms_jobs::claim_next(&pool, "probe")
        .await
        .expect("claim")
        .expect("a job");
    assert_eq!(
        job.payload["n"], 1,
        "the first enqueue's payload, not the ignored second one"
    );
    assert_eq!(job.attempts, 1);

    // Claimed and not yet completed: a second claim of the same kind finds
    // nothing else pending (there's only ever the one row here), proving
    // the row is genuinely locked, not just returned twice.
    assert!(
        mlms_jobs::claim_next(&pool, "probe")
            .await
            .expect("claim")
            .is_none()
    );

    mlms_jobs::record_failure(&pool, &job, "simulated failure")
        .await
        .expect("record failure");
    let (status, run_at_future): (String, bool) =
        sqlx::query("SELECT status, run_at > now() FROM jobs WHERE id = $1")
            .bind(job.id)
            .fetch_one(&pool)
            .await
            .map(|row| (row.get(0), row.get(1)))
            .expect("job row");
    assert_eq!(status, "pending");
    assert!(run_at_future, "backoff should push run_at into the future");

    // Still backed off: not claimable yet.
    assert!(
        mlms_jobs::claim_next(&pool, "probe")
            .await
            .expect("claim")
            .is_none()
    );

    // Force it due now — a real worker would just wait, but this test
    // shouldn't have to sleep out the backoff to prove the retry path works.
    sqlx::query("UPDATE jobs SET run_at = now() WHERE id = $1")
        .bind(job.id)
        .execute(&pool)
        .await
        .expect("force due");
    let retried = mlms_jobs::claim_next(&pool, "probe")
        .await
        .expect("claim")
        .expect("retried job");
    assert_eq!(retried.attempts, 2);

    mlms_jobs::complete(&pool, retried.id)
        .await
        .expect("complete");
    let status: String = sqlx::query_scalar("SELECT status FROM jobs WHERE id = $1")
        .bind(retried.id)
        .fetch_one(&pool)
        .await
        .expect("status");
    assert_eq!(status, "succeeded");
}
