//! Staff and parent-teacher meetings (PLAN.md §6) against real
//! Postgres: any owner/admin/teacher can schedule one and invite anyone,
//! the creator joins as host and every other invitee as a speaker, joining
//! is gated by an uninvited caller and by the meeting's own time window,
//! and only the creator may cancel it. Also: weekly
//! recurring series, participant management without cancel-and-recreate,
//! guardian name search, and a start-soon reminder job. Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::json;

async fn user_id(env: &TestEnv, host: &str, token: &str) -> String {
    let (status, me) = call(&env.lms, Method::GET, host, "/v1/me", Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    me["id"].as_str().expect("id").to_owned()
}

#[tokio::test]
async fn a_parent_teacher_meeting_is_scheduled_joined_and_cancelled() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("hps", "owner@hps.edu.pk").await;
    let teacher = env
        .user_with_role(&host, "teacher@hps.edu.pk", "Teacher T", "teacher")
        .await;
    let student = env
        .user_with_role(&host, "student@hps.edu.pk", "Stu Dent", "student")
        .await;
    let teacher_id = user_id(&env, &host, &teacher).await;

    // A student can't schedule a meeting.
    let (status, refused) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&student),
        Some(json!({
            "kind": "parent_teacher", "title": "Ali's progress",
            "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z",
            "participant_user_ids": [teacher_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // An invalid kind is refused.
    let (status, bad_kind) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "book-club", "title": "Ali's progress",
            "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_kind}");

    // The owner schedules a parent-teacher meeting, inviting the teacher
    // (the caller is added automatically, even though not named here).
    let (status, meeting) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "parent_teacher", "title": "Ali's progress",
            "starts_at": "2020-01-01T00:00:00Z", "ends_at": "2100-01-01T00:00:00Z",
            "notes": "Discuss term 1 grades",
            "participant_user_ids": [teacher_id, teacher_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{meeting}");
    assert_eq!(meeting["kind"], "parent_teacher");
    let meeting_id = meeting["id"].as_str().expect("id").to_owned();

    // Both invitees see it in their own upcoming meetings; the uninvited
    // student doesn't.
    let (_, owner_meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(owner_meetings.as_array().expect("array").len(), 1);
    let (_, teacher_meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(teacher_meetings.as_array().expect("array").len(), 1);
    let (_, student_meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&student),
        None,
    )
    .await;
    assert!(student_meetings.as_array().expect("array").is_empty());

    // Both the creator and the invitee, but not the student, may view it.
    let lms = &env.lms;
    let get_meeting = |token: String| {
        let host = host.clone();
        let meeting_id = meeting_id.clone();
        async move {
            call(
                lms,
                Method::GET,
                &host,
                &format!("/v1/meetings/{meeting_id}"),
                Some(&token),
                None,
            )
            .await
        }
    };
    let (status, _) = get_meeting(owner.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_meeting(teacher.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_meeting(student.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The participant list names both invitees.
    let (status, participants) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants"),
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{participants}");
    assert_eq!(participants.as_array().expect("array").len(), 2);

    // The creator joins as host; the invited teacher joins as a speaker
    // (not a viewer -- both sides of the conversation need to publish).
    let (status, owner_join) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/join"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{owner_join}");
    assert_eq!(owner_join["role"], "host");

    let (status, teacher_join) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/join"),
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{teacher_join}");
    assert_eq!(teacher_join["role"], "speaker");

    // The uninvited student is refused outright.
    let (status, student_join) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/join"),
        Some(&student),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{student_join}");

    // Only the creator may cancel it.
    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/meetings/{meeting_id}"),
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/meetings/{meeting_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, gone) = get_meeting(owner.clone()).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{gone}");
}

#[tokio::test]
async fn joining_a_staff_meeting_is_gated_by_its_time_window() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("gps", "owner@gps.edu.pk").await;
    let teacher = env
        .user_with_role(&host, "teacher@gps.edu.pk", "Teacher G", "teacher")
        .await;
    let teacher_id = user_id(&env, &host, &teacher).await;

    let (status, meeting) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "staff", "title": "Staff sync",
            "starts_at": "2099-01-01T00:00:00Z", "ends_at": "2099-01-01T01:00:00Z",
            "participant_user_ids": [teacher_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{meeting}");
    let meeting_id = meeting["id"].as_str().expect("id").to_owned();

    // Too early for the invited teacher...
    let (status, too_early) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/join"),
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{too_early}");
    assert_eq!(too_early["detail"], "This meeting hasn't started yet");

    // ...but the creator may start it early.
    let (status, host_join) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/join"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{host_join}");
}

#[tokio::test]
async fn repeat_weekly_count_creates_a_series_cancellable_one_at_a_time_or_all_together() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("wks", "owner@wks.edu.pk").await;

    // A single meeting (the default) gets no series_id.
    let (status, single) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "staff", "title": "One-off",
            "starts_at": "2099-01-01T00:00:00Z", "ends_at": "2099-01-01T01:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{single}");
    assert!(single["series_id"].is_null());

    // An out-of-range count is refused.
    let (status, bad_count) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "staff", "title": "Too many",
            "starts_at": "2099-01-01T00:00:00Z", "ends_at": "2099-01-01T01:00:00Z",
            "repeat_weekly_count": 13
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_count}");

    // Three weekly occurrences share one series_id.
    let (status, first) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "staff", "title": "Weekly sync",
            "starts_at": "2099-02-01T09:00:00Z", "ends_at": "2099-02-01T09:30:00Z",
            "repeat_weekly_count": 3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let series_id = first["series_id"].as_str().expect("series_id").to_owned();
    assert_eq!(first["starts_at"], "2099-02-01T09:00:00+00:00");

    let (_, meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&owner),
        None,
    )
    .await;
    let series: Vec<_> = meetings
        .as_array()
        .expect("array")
        .iter()
        .filter(|m| m["series_id"].as_str() == Some(&series_id))
        .collect();
    assert_eq!(series.len(), 3, "{meetings}");
    let mut starts: Vec<&str> = series
        .iter()
        .map(|m| m["starts_at"].as_str().expect("starts_at"))
        .collect();
    starts.sort_unstable();
    assert_eq!(
        starts,
        [
            "2099-02-01T09:00:00+00:00",
            "2099-02-08T09:00:00+00:00",
            "2099-02-15T09:00:00+00:00"
        ]
    );

    let second_id = series
        .iter()
        .find(|m| m["starts_at"] == "2099-02-08T09:00:00+00:00")
        .expect("second occurrence")["id"]
        .as_str()
        .expect("id")
        .to_owned();

    // Cancelling one occurrence (the default) leaves the other two.
    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/meetings/{second_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&owner),
        None,
    )
    .await;
    let remaining = meetings
        .as_array()
        .expect("array")
        .iter()
        .filter(|m| m["series_id"].as_str() == Some(&series_id))
        .count();
    assert_eq!(remaining, 2, "{meetings}");

    // Cancelling any remaining occurrence with whole_series=true removes
    // every occurrence still in the series.
    let first_id = first["id"].as_str().expect("id");
    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/meetings/{first_id}?whole_series=true"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&owner),
        None,
    )
    .await;
    let remaining = meetings
        .as_array()
        .expect("array")
        .iter()
        .filter(|m| m["series_id"].as_str() == Some(&series_id))
        .count();
    assert_eq!(remaining, 0, "{meetings}");
    // The unrelated single meeting from earlier is untouched.
    assert_eq!(meetings.as_array().expect("array").len(), 1, "{meetings}");
}

#[tokio::test]
async fn participants_can_be_added_and_removed_without_recreating_the_meeting() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("wpm", "owner@wpm.edu.pk").await;
    let teacher = env
        .user_with_role(&host, "teacher@wpm.edu.pk", "Teacher W", "teacher")
        .await;
    let teacher_id = user_id(&env, &host, &teacher).await;
    let student = env
        .user_with_role(&host, "student@wpm.edu.pk", "Stu W", "student")
        .await;

    let (status, meeting) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "staff", "title": "Sync",
            "starts_at": "2099-01-01T00:00:00Z", "ends_at": "2099-01-01T01:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{meeting}");
    let meeting_id = meeting["id"].as_str().expect("id").to_owned();
    let owner_id = meeting["created_by"]
        .as_str()
        .expect("created_by")
        .to_owned();

    // Only the creator may add a participant.
    let (status, refused) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants"),
        Some(&teacher),
        Some(json!({ "user_id": teacher_id })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // An unknown user is refused.
    let (status, unknown) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants"),
        Some(&owner),
        Some(json!({ "user_id": "00000000-0000-0000-0000-000000000000" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{unknown}");

    // The creator adds the teacher.
    let (status, added) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants"),
        Some(&owner),
        Some(json!({ "user_id": teacher_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added.as_array().expect("array").len(), 2);
    let (status, teacher_meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(teacher_meetings.as_array().expect("array").len(), 1);

    // Adding the same person again is a conflict.
    let (status, dup) = call(
        &env.lms,
        Method::POST,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants"),
        Some(&owner),
        Some(json!({ "user_id": teacher_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup}");

    // The creator themself can't be removed this way.
    let (status, cant_remove_creator) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants/{owner_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{cant_remove_creator}"
    );

    // The creator removes the teacher; the meeting itself still exists.
    let (status, _) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants/{teacher_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, teacher_meetings) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/me/meetings",
        Some(&teacher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(teacher_meetings.as_array().expect("array").is_empty());
    let (status, still_there) = call(
        &env.lms,
        Method::GET,
        &host,
        &format!("/v1/meetings/{meeting_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{still_there}");

    // Removing someone never invited is a 404.
    let student_id = user_id(&env, &host, &student).await;
    let (status, never_invited) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/meetings/{meeting_id}/participants/{student_id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{never_invited}");
}

#[tokio::test]
async fn guardian_search_matches_by_name_and_is_gated_to_meeting_hosts() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("wgs", "owner@wgs.edu.pk").await;
    let student_token = env
        .user_with_role(&host, "student@wgs.edu.pk", "Stu G", "student")
        .await;

    // Admits a student with a guardian named "Ayesha Malik" to search for.
    let (status, admitted) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/students",
        Some(&owner),
        Some(json!({
            "first_name": "Ali", "last_name": "Raza", "date_of_birth": "2012-01-01",
            "guardians": [{
                "first_name": "Ayesha", "last_name": "Malik",
                "email": "ayesha.malik@wgs.example.com",
                "relationship": "mother",
                "consent_recorded": true
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");

    // A student (not a host) is refused.
    let (status, refused) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/meetings/guardian-search?q=Ayesha",
        Some(&student_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // An empty term is refused.
    let (status, empty) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/meetings/guardian-search?q=",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{empty}");

    // A name substring, case-insensitively, finds the guardian.
    let (status, found) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/meetings/guardian-search?q=ayesha",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    let results = found.as_array().expect("array");
    assert_eq!(results.len(), 1, "{found}");
    assert_eq!(results[0]["display_name"], "Ayesha Malik");

    // A name that doesn't match finds nothing.
    let (status, none) = call(
        &env.lms,
        Method::GET,
        &host,
        "/v1/meetings/guardian-search?q=Nobody",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{none}");
    assert!(none.as_array().expect("array").is_empty());
}

#[tokio::test]
async fn a_meeting_reminder_is_scheduled_and_sent_to_every_participant_once() {
    let env = TestEnv::start_with(|settings| {
        settings.jobs.meeting_reminder_lead_secs = 0;
    })
    .await;
    let (host, owner) = env.organization("wmr", "owner@wmr.edu.pk").await;
    let teacher = env
        .user_with_role(&host, "teacher@wmr.edu.pk", "Teacher M", "teacher")
        .await;
    let teacher_id = user_id(&env, &host, &teacher).await;

    let starts_at = chrono_now_plus_secs(10);
    let (status, meeting) = call(
        &env.lms,
        Method::POST,
        &host,
        "/v1/meetings",
        Some(&owner),
        Some(json!({
            "kind": "parent_teacher", "title": "Progress review",
            "starts_at": starts_at, "ends_at": "2099-01-01T00:30:00Z",
            "participant_user_ids": [teacher_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{meeting}");

    let (mailer, outbox) = mlms_mail::Mailer::memory();
    let worker = workers::Worker::from_settings(&env.settings)
        .expect("worker")
        .with_mailer(mailer);
    let processed = worker.run_once().await.expect("run_once");
    assert!(
        processed,
        "the due meeting's reminder should be claimed and sent"
    );

    let owner_email = outbox.last_to("owner@wmr.edu.pk").expect("owner reminder");
    assert!(
        owner_email.subject.contains("Progress review"),
        "{}",
        owner_email.subject
    );
    let teacher_email = outbox
        .last_to("teacher@wmr.edu.pk")
        .expect("teacher reminder");
    assert!(
        teacher_email.subject.contains("Progress review"),
        "{}",
        teacher_email.subject
    );

    // Running again doesn't re-send: the job already succeeded, and the
    // dedupe key (the meeting's own id) stops a second enqueue.
    let before = outbox.messages().len();
    worker.run_once().await.expect("run_once again");
    assert_eq!(outbox.messages().len(), before, "no duplicate reminder");
}

/// A `starts_at` this many seconds from now, formatted as the RFC 3339
/// string `/v1/meetings` expects. Dependency-free civil-calendar formatting
/// (the same approach `mlms_mail::ses` uses for `x-amz-date`) -- this
/// workspace still has no date/time crate, and a far-future `ends_at`
/// fixture already covers "ends_at after starts_at", so this only needs to
/// produce a valid, imminent RFC 3339 instant.
fn chrono_now_plus_secs(secs: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_secs() as i64
        + secs;
    let days = now.div_euclid(86_400);
    let secs_of_day = now.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}
