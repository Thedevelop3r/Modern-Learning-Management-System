//! Background job worker: the `workers` binary that runs queued and
//! scheduled jobs.
//!
//! Four job kinds: assignment due-date reminders, pushed and emailed to
//! every enrolled, not-yet-submitted student; class reminders, pushed and
//! emailed ahead of a weekly timetable period's next occurrence; meeting
//! reminders, pushed and emailed ahead of a scheduled meeting's `starts_at`
//! to every invitee; and video transcoding to HLS, the one kind `lms-api::content.rs` enqueues itself
//! rather than something scheduled here from a due-time scan -- see
//! `process_video_transcode`'s own doc comment for the real caveats.
//! Assignment and meeting
//! reminders share the simpler shape specifically because `due_at`/
//! `starts_at` are already absolute `timestamptz`s — comparable to `now()`
//! with no timezone reasoning needed — while a recurring weekly class time
//! (`timetable_periods.day_of_week` + `starts_at`, no date) needs real IANA
//! timezone/DST-aware "next occurrence" math. That math turned out not to
//! need a new Rust dependency (no `chrono-tz`/`jiff` anywhere in this
//! codebase, still): Postgres already ships the IANA tz database, so
//! `schedule_class_reminders` does the whole computation in SQL via
//! `AT TIME ZONE`, keyed off each organisation's own `timezone` (set at
//! signup, control-database `organizations.timezone`).
//!
//! Every job kind shares one `jobs` table per tenant database
//! (`mlms_jobs`) and one worker loop: for every active organisation,
//! schedule newly-due work, then claim and process one job of each kind.
//! A single `Worker` handles every tenant sequentially rather than one task
//! per tenant — deliberately simple for this project's current scale;
//! PLAN.md's own NATS JetStream option is the scale-up path if a future
//! job kind needs real concurrency.

mod recorder;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use mlms_config::Settings;
use mlms_core::TenantId;
use mlms_secrets::SecretBox;
use mlms_tenancy::TenantRegistry;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Idle poll interval when the last tick found nothing to do.
const POLL_INTERVAL: Duration = Duration::from_secs(5);
const VIDEO_UPLOAD_TTL_SECS: f64 = 15.0 * 60.0;
const VIDEO_UPLOAD_RETRY_SECS: f64 = 30.0;

const ASSIGNMENT_DUE_REMINDER: &str = "assignment_due_reminder";
const CLASS_REMINDER: &str = "class_reminder";
const MEETING_REMINDER: &str = "meeting_reminder";
const FEE_REMINDER: &str = "fee_reminder";
const WEBHOOK_DELIVERY: &str = "webhook_delivery";
/// Must match `lms_api::content::VIDEO_TRANSCODE` -- `lms-api` enqueues
/// this kind itself, the one job kind in this file nothing here
/// schedules.
const VIDEO_TRANSCODE: &str = "video_transcode";
const LIVE_RECORDING: &str = "live_recording";

/// How wide a window each scheduling tick scans ahead of the reminder lead
/// time. An assignment (or class occurrence) is picked up once its due
/// instant first falls within `[lead, lead + SCHEDULE_WINDOW)`; as long as
/// this window is at least as wide as how long the worker might go between
/// ticks under load, nothing falls through the gap between two scheduling
/// passes.
const SCHEDULE_WINDOW: Duration = Duration::from_secs(300);

pub struct Worker {
    control: PgPool,
    registry: Arc<TenantRegistry>,
    mailer: mlms_mail::Mailer,
    pusher: mlms_push::Pusher,
    http: reqwest::Client,
    reminder_lead: Duration,
    class_reminder_lead: Duration,
    meeting_reminder_lead: Duration,
    migration_check_interval: Duration,
    /// Tenant buckets for video source/HLS-output objects.
    storage: mlms_storage::S3Client,
    object_storage: Arc<mlms_config::ObjectStorageSettings>,
    /// `None` unless `settings.transcode.ffmpeg_path` is configured -- see
    /// `mlms_config::TranscodeSettings`'s own doc comment.
    ffmpeg_path: Option<String>,
    /// Room token issuer and SFU signalling URL used by the live-class
    /// `LiveRole::Recorder` worker.
    room_tokens: mlms_live::RoomTokenKeys,
    signalling_url: String,
    secrets: SecretBox,
}

impl Worker {
    pub fn from_settings(settings: &Settings) -> anyhow::Result<Self> {
        let control = mlms_db::connect_lazy(&settings.control_database)?;
        let secrets = SecretBox::from_hex(&settings.secrets.encryption_key)?;
        let worker_secrets = SecretBox::from_hex(&settings.secrets.encryption_key)?;
        let registry = Arc::new(TenantRegistry::new(
            control.clone(),
            settings.platform_domain.clone(),
            secrets,
            &settings.tenant_databases,
        ));
        // Reminders reach LMS mailboxes and development fake inboxes there,
        // not over SMTP.
        let mailer = mlms_lmsmail::LmsMail::new(registry.clone(), &settings.platform_domain)
            .route_through(mlms_mail::Mailer::from_settings(&settings.mail)?);
        let mailer = if settings.fake_mail_active() {
            mlms_fakemail::FakeMail::new(control.clone(), &settings.fake_mail.domain)
                .route_through(mailer)
        } else {
            mailer
        };
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;
        let room_tokens = mlms_live::RoomTokenKeys::new(
            settings.live.room_token_secret.as_bytes(),
            Duration::from_secs(settings.live.room_token_ttl_secs),
        );
        Ok(Self {
            control,
            registry,
            mailer,
            pusher: mlms_push::Pusher::from_settings(&settings.push)?,
            http,
            reminder_lead: Duration::from_secs(settings.jobs.assignment_reminder_lead_secs),
            class_reminder_lead: Duration::from_secs(settings.jobs.class_reminder_lead_secs),
            meeting_reminder_lead: Duration::from_secs(settings.jobs.meeting_reminder_lead_secs),
            migration_check_interval: Duration::from_secs(
                settings.jobs.migration_check_interval_secs,
            ),
            storage: mlms_storage::client(&settings.object_storage),
            object_storage: Arc::new(settings.object_storage.clone()),
            ffmpeg_path: settings.transcode.ffmpeg_path.clone(),
            room_tokens,
            signalling_url: settings.live.signalling_url.clone(),
            secrets: worker_secrets,
        })
    }

    /// Replaces the mailer (tests use an in-memory one).
    pub fn with_mailer(mut self, mailer: mlms_mail::Mailer) -> Self {
        self.mailer = mailer;
        self
    }

    /// Replaces the pusher (tests use an in-memory one).
    pub fn with_pusher(mut self, pusher: mlms_push::Pusher) -> Self {
        self.pusher = pusher;
        self
    }

    /// Loops until `shutdown` resolves: schedule and process due work every
    /// tick, polling immediately again if the last tick found work (so a
    /// backlog drains quickly) or after [`POLL_INTERVAL`] if it didn't.
    pub async fn run_until(&self, shutdown: impl Future<Output = ()>) {
        tokio::pin!(shutdown);
        loop {
            let processed = match self.run_once().await {
                Ok(processed) => processed,
                Err(err) => {
                    tracing::error!("worker loop error: {err:#}");
                    false
                }
            };
            let delay = if processed {
                Duration::ZERO
            } else {
                POLL_INTERVAL
            };
            tokio::select! {
                () = &mut shutdown => {
                    tracing::info!("workers shutting down");
                    return;
                }
                () = tokio::time::sleep(delay) => {}
            }
        }
    }

    /// Schedules and processes one job of each kind across every active
    /// tenant. Returns whether any job was actually processed, so
    /// [`Self::run_until`] can skip its idle delay under load.
    pub async fn run_once(&self) -> anyhow::Result<bool> {
        if let Err(err) = self.check_tenant_migrations().await {
            tracing::error!("checking tenant migration status failed: {err:#}");
        }
        let tenants: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT id, timezone FROM organizations WHERE status = 'active'")
                .fetch_all(&self.control)
                .await?;
        let mut processed_any = false;
        for (tenant_id, timezone) in tenants {
            let pool = match self.registry.pool(TenantId::from_uuid(tenant_id)).await {
                Ok(pool) => pool,
                Err(err) => {
                    tracing::error!(%tenant_id, "opening tenant pool failed: {err:#}");
                    continue;
                }
            };
            if let Err(err) = self.schedule_assignment_reminders(&pool).await {
                tracing::error!(%tenant_id, "scheduling assignment reminders failed: {err:#}");
            }
            if let Err(err) = self.schedule_class_reminders(&pool, &timezone).await {
                tracing::error!(%tenant_id, "scheduling class reminders failed: {err:#}");
            }
            if let Err(err) = self.schedule_meeting_reminders(&pool).await {
                tracing::error!(%tenant_id, "scheduling meeting reminders failed: {err:#}");
            }
            if let Err(err) = self.schedule_fee_reminders(&pool, &timezone).await {
                tracing::error!(%tenant_id, "scheduling fee reminders failed: {err:#}");
            }
            let from = self.sending_address(tenant_id).await;
            match mlms_jobs::claim_next(&pool, ASSIGNMENT_DUE_REMINDER).await {
                Ok(Some(job)) => {
                    processed_any = true;
                    let result = self
                        .process_assignment_reminder(&pool, &job, from.as_deref())
                        .await;
                    self.finish_job(&pool, tenant_id, &job, result).await;
                }
                Ok(None) => {}
                Err(err) => tracing::error!(%tenant_id, "claiming job failed: {err:#}"),
            }
            match mlms_jobs::claim_next(&pool, CLASS_REMINDER).await {
                Ok(Some(job)) => {
                    processed_any = true;
                    let result = self
                        .process_class_reminder(&pool, &job, from.as_deref())
                        .await;
                    self.finish_job(&pool, tenant_id, &job, result).await;
                }
                Ok(None) => {}
                Err(err) => tracing::error!(%tenant_id, "claiming job failed: {err:#}"),
            }
            match mlms_jobs::claim_next(&pool, MEETING_REMINDER).await {
                Ok(Some(job)) => {
                    processed_any = true;
                    let result = self
                        .process_meeting_reminder(&pool, &job, from.as_deref())
                        .await;
                    self.finish_job(&pool, tenant_id, &job, result).await;
                }
                Ok(None) => {}
                Err(err) => tracing::error!(%tenant_id, "claiming job failed: {err:#}"),
            }
            match mlms_jobs::claim_next(&pool, FEE_REMINDER).await {
                Ok(Some(job)) => {
                    processed_any = true;
                    let result = self
                        .process_fee_reminder(&pool, &job, from.as_deref())
                        .await;
                    self.finish_job(&pool, tenant_id, &job, result).await;
                }
                Ok(None) => {}
                Err(err) => tracing::error!(%tenant_id, "claiming job failed: {err:#}"),
            }
            match mlms_jobs::claim_next(&pool, WEBHOOK_DELIVERY).await {
                Ok(Some(job)) => {
                    processed_any = true;
                    let result = self.process_webhook_delivery(&pool, &job).await;
                    self.finish_job(&pool, tenant_id, &job, result).await;
                }
                Ok(None) => {}
                Err(err) => tracing::error!(%tenant_id, "claiming job failed: {err:#}"),
            }
            match mlms_jobs::claim_next(&pool, VIDEO_TRANSCODE).await {
                Ok(Some(job)) => {
                    processed_any = true;
                    let result = self.process_video_transcode(&pool, tenant_id, &job).await;
                    match result {
                        Ok(TranscodeDisposition::Complete) => {
                            self.finish_job(&pool, tenant_id, &job, Ok(())).await;
                        }
                        Ok(TranscodeDisposition::Deferred) => {}
                        Err(err) => {
                            self.finish_job(&pool, tenant_id, &job, Err(err)).await;
                        }
                    }
                }
                Ok(None) => {}
                Err(err) => tracing::error!(%tenant_id, "claiming job failed: {err:#}"),
            }
            match mlms_jobs::claim_next(&pool, LIVE_RECORDING).await {
                Ok(Some(job)) => {
                    processed_any = true;
                    let result = self.process_live_recording(&pool, tenant_id, &job).await;
                    self.finish_job(&pool, tenant_id, &job, result).await;
                }
                Ok(None) => {}
                Err(err) => tracing::error!(%tenant_id, "claiming job failed: {err:#}"),
            }
        }
        Ok(processed_any)
    }

    async fn sending_address(&self, tenant_id: Uuid) -> Option<String> {
        let domain: Option<String> = sqlx::query_scalar(
            "SELECT domain FROM mail_domains WHERE organization_id = $1 AND status = 'verified'",
        )
        .bind(tenant_id)
        .fetch_optional(&self.control)
        .await
        .unwrap_or_else(|err| {
            tracing::warn!(%tenant_id, "looking up sending domain failed: {err}");
            None
        });
        domain.map(|domain| format!("no-reply@{domain}"))
    }

    /// Completes or records the failure of a just-processed job — the
    /// common tail both job kinds' claim-and-process step shares.
    async fn finish_job(
        &self,
        pool: &PgPool,
        tenant_id: Uuid,
        job: &mlms_jobs::Job,
        result: anyhow::Result<()>,
    ) {
        match result {
            Ok(()) => {
                if let Err(err) = mlms_jobs::complete(pool, job.id).await {
                    tracing::error!(%tenant_id, job_id = %job.id, "completing job failed: {err:#}");
                }
            }
            Err(err) => {
                if let Err(record_err) =
                    mlms_jobs::record_failure(pool, job, &format!("{err:#}")).await
                {
                    tracing::error!(%tenant_id, job_id = %job.id, "recording job failure failed: {record_err:#}");
                }
            }
        }
    }

    async fn schedule_assignment_reminders(&self, pool: &PgPool) -> anyhow::Result<()> {
        let lead_secs = self.reminder_lead.as_secs_f64();
        let window_secs = SCHEDULE_WINDOW.as_secs_f64();
        let due: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM assignments \
             WHERE published = true AND due_at IS NOT NULL \
               AND due_at >= now() + make_interval(secs => $1) \
               AND due_at <  now() + make_interval(secs => $1 + $2)",
        )
        .bind(lead_secs)
        .bind(window_secs)
        .fetch_all(pool)
        .await?;
        for assignment_id in due {
            mlms_jobs::enqueue(
                pool,
                ASSIGNMENT_DUE_REMINDER,
                json!({ "assignment_id": assignment_id }),
                Some(&assignment_id.to_string()),
            )
            .await?;
        }
        Ok(())
    }

    async fn process_assignment_reminder(
        &self,
        pool: &PgPool,
        job: &mlms_jobs::Job,
        from: Option<&str>,
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Payload {
            assignment_id: Uuid,
        }
        let payload: Payload = serde_json::from_value(job.payload.clone())?;

        #[derive(sqlx::FromRow)]
        struct AssignmentRow {
            title: String,
            section_id: Uuid,
            due_at: Option<String>,
        }
        let assignment: Option<AssignmentRow> = sqlx::query_as(
            "SELECT title, section_id, to_json(due_at) #>> '{}' AS due_at \
             FROM assignments WHERE id = $1",
        )
        .bind(payload.assignment_id)
        .fetch_optional(pool)
        .await?;
        // Deleted since it was scheduled: nothing left to remind anyone about.
        let Some(assignment) = assignment else {
            return Ok(());
        };

        #[derive(sqlx::FromRow)]
        struct StudentRow {
            user_id: Uuid,
            email: String,
            display_name: String,
        }
        let students: Vec<StudentRow> = sqlx::query_as(
            "SELECT u.id AS user_id, u.email, u.display_name \
             FROM enrollments e \
             JOIN users u ON u.id = e.student_user_id \
             WHERE e.section_id = $1 AND e.status = 'active' \
               AND NOT EXISTS ( \
                 SELECT 1 FROM assignment_submissions s \
                 WHERE s.assignment_id = $2 AND s.student_user_id = e.student_user_id \
               )",
        )
        .bind(assignment.section_id)
        .bind(payload.assignment_id)
        .fetch_all(pool)
        .await?;

        let when = assignment.due_at.as_deref().unwrap_or("soon");
        let subject = format!("Assignment due soon: {}", assignment.title);
        let body = format!("\"{}\" is due {when}.", assignment.title);
        for student in students {
            if mlms_notify::email_enabled(
                pool,
                student.user_id,
                mlms_notify::kinds::ASSIGNMENT_REMINDER,
            )
            .await
                && let Err(err) = self
                    .mailer
                    .send_as(
                        mlms_mail::Email {
                            to: student.email.clone(),
                            subject: subject.clone(),
                            text: body.clone(),
                        },
                        from,
                    )
                    .await
            {
                // Matches announcements.rs::notify_section's own treatment
                // of its email step: one student's bad address shouldn't
                // fail the whole job (and so retry-spam every other
                // student who already got notified).
                tracing::warn!(
                    user_id = %student.user_id,
                    display_name = student.display_name,
                    error = %err,
                    "assignment reminder email failed"
                );
            }
            mlms_notify::notify(
                pool,
                &self.pusher,
                mlms_notify::Notification {
                    user_id: student.user_id,
                    kind: mlms_notify::kinds::ASSIGNMENT_REMINDER,
                    title: &subject,
                    body: &body,
                },
            )
            .await;
        }
        Ok(())
    }

    /// Finds every weekly timetable period whose next occurrence — computed
    /// in `timezone` (the owning organisation's own IANA zone, real
    /// DST-aware via Postgres's `AT TIME ZONE`, not this crate's own math)
    /// — first falls within the scheduling window, and enqueues a reminder
    /// for it. The dedupe key includes the occurrence's local date, not just
    /// the period id: the same weekly period recurs every week, so each
    /// week's occurrence needs its own key, unlike an assignment's `due_at`
    /// which only ever needs reminding once.
    async fn schedule_class_reminders(&self, pool: &PgPool, timezone: &str) -> anyhow::Result<()> {
        let lead_secs = self.class_reminder_lead.as_secs_f64();
        let window_secs = SCHEDULE_WINDOW.as_secs_f64();
        #[derive(sqlx::FromRow)]
        struct Occurrence {
            period_id: Uuid,
            next_local_date: String,
        }
        let due: Vec<Occurrence> = sqlx::query_as(
            "SELECT period_id, next_local_date::text AS next_local_date FROM ( \
                 SELECT tp.id AS period_id, \
                        ((now() AT TIME ZONE $1)::date \
                          + (((tp.day_of_week - extract(dow FROM ((now() AT TIME ZONE $1)::date))::int) + 7) % 7) \
                        ) AS next_local_date, \
                        tp.starts_at \
                 FROM timetable_periods tp \
             ) occurrences \
             WHERE (next_local_date + starts_at) AT TIME ZONE $1 >= now() + make_interval(secs => $2) \
               AND (next_local_date + starts_at) AT TIME ZONE $1 <  now() + make_interval(secs => $2 + $3)",
        )
        .bind(timezone)
        .bind(lead_secs)
        .bind(window_secs)
        .fetch_all(pool)
        .await?;
        for occurrence in due {
            let dedupe_key = format!("{}:{}", occurrence.period_id, occurrence.next_local_date);
            mlms_jobs::enqueue(
                pool,
                CLASS_REMINDER,
                json!({ "period_id": occurrence.period_id }),
                Some(&dedupe_key),
            )
            .await?;
        }
        Ok(())
    }

    async fn process_class_reminder(
        &self,
        pool: &PgPool,
        job: &mlms_jobs::Job,
        from: Option<&str>,
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Payload {
            period_id: Uuid,
        }
        let payload: Payload = serde_json::from_value(job.payload.clone())?;

        #[derive(sqlx::FromRow)]
        struct PeriodRow {
            section_id: Uuid,
            course_code: String,
            course_title: String,
            section_code: String,
            starts_at: String,
            location: Option<String>,
        }
        let period: Option<PeriodRow> = sqlx::query_as(
            "SELECT tp.section_id, c.code AS course_code, c.title AS course_title, \
                    s.code AS section_code, to_char(tp.starts_at, 'HH24:MI') AS starts_at, tp.location \
             FROM timetable_periods tp \
             JOIN sections s ON s.id = tp.section_id \
             JOIN course_offerings o ON o.id = s.offering_id \
             JOIN courses c ON c.id = o.course_id \
             WHERE tp.id = $1",
        )
        .bind(payload.period_id)
        .fetch_optional(pool)
        .await?;
        // Deleted since it was scheduled: nothing left to remind anyone about.
        let Some(period) = period else {
            return Ok(());
        };

        #[derive(sqlx::FromRow)]
        struct StudentRow {
            user_id: Uuid,
            email: String,
            display_name: String,
        }
        let students: Vec<StudentRow> = sqlx::query_as(
            "SELECT u.id AS user_id, u.email, u.display_name \
             FROM enrollments e \
             JOIN users u ON u.id = e.student_user_id \
             WHERE e.section_id = $1 AND e.status = 'active'",
        )
        .bind(period.section_id)
        .fetch_all(pool)
        .await?;

        let location = period.location.as_deref().unwrap_or("no room set");
        let subject = format!(
            "Class starting soon: {} {}",
            period.course_code, period.section_code
        );
        let body = format!(
            "\"{} · {}\" starts at {} ({}).",
            period.course_code, period.course_title, period.starts_at, location
        );
        for student in students {
            if mlms_notify::email_enabled(pool, student.user_id, mlms_notify::kinds::CLASS_REMINDER)
                .await
                && let Err(err) = self
                    .mailer
                    .send_as(mlms_mail::Email {
                        to: student.email.clone(),
                        subject: subject.clone(),
                        text: body.clone(),
                    }, from)
                    .await
            {
                // Matches process_assignment_reminder's own treatment of its
                // email step: one student's bad address shouldn't fail the
                // whole job.
                tracing::warn!(
                    user_id = %student.user_id,
                    display_name = student.display_name,
                    error = %err,
                    "class reminder email failed"
                );
            }
            mlms_notify::notify(
                pool,
                &self.pusher,
                mlms_notify::Notification {
                    user_id: student.user_id,
                    kind: mlms_notify::kinds::CLASS_REMINDER,
                    title: &subject,
                    body: &body,
                },
            )
            .await;
        }
        Ok(())
    }

    /// Finds every meeting whose `starts_at` first falls within the
    /// scheduling window and enqueues a reminder for it -- `starts_at` is
    /// an absolute `timestamptz`, so this needs no timezone reasoning,
    /// unlike [`Self::schedule_class_reminders`]'s recurring local time.
    async fn schedule_meeting_reminders(&self, pool: &PgPool) -> anyhow::Result<()> {
        let lead_secs = self.meeting_reminder_lead.as_secs_f64();
        let window_secs = SCHEDULE_WINDOW.as_secs_f64();
        let due: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM meetings \
             WHERE starts_at >= now() + make_interval(secs => $1) \
               AND starts_at <  now() + make_interval(secs => $1 + $2)",
        )
        .bind(lead_secs)
        .bind(window_secs)
        .fetch_all(pool)
        .await?;
        for meeting_id in due {
            mlms_jobs::enqueue(
                pool,
                MEETING_REMINDER,
                json!({ "meeting_id": meeting_id }),
                Some(&meeting_id.to_string()),
            )
            .await?;
        }
        Ok(())
    }

    async fn process_meeting_reminder(
        &self,
        pool: &PgPool,
        job: &mlms_jobs::Job,
        from: Option<&str>,
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Payload {
            meeting_id: Uuid,
        }
        let payload: Payload = serde_json::from_value(job.payload.clone())?;

        #[derive(sqlx::FromRow)]
        struct MeetingRow {
            title: String,
            starts_at: String,
        }
        let meeting: Option<MeetingRow> = sqlx::query_as(
            "SELECT title, to_char(starts_at, 'HH24:MI') AS starts_at FROM meetings WHERE id = $1",
        )
        .bind(payload.meeting_id)
        .fetch_optional(pool)
        .await?;
        // Cancelled since it was scheduled: nothing left to remind anyone about.
        let Some(meeting) = meeting else {
            return Ok(());
        };

        #[derive(sqlx::FromRow)]
        struct ParticipantRow {
            user_id: Uuid,
            email: String,
            display_name: String,
        }
        let participants: Vec<ParticipantRow> = sqlx::query_as(
            "SELECT u.id AS user_id, u.email, u.display_name \
             FROM meeting_participants p \
             JOIN users u ON u.id = p.user_id \
             WHERE p.meeting_id = $1",
        )
        .bind(payload.meeting_id)
        .fetch_all(pool)
        .await?;

        let subject = format!("Meeting starting soon: {}", meeting.title);
        let body = format!("\"{}\" starts at {}.", meeting.title, meeting.starts_at);
        for participant in participants {
            if mlms_notify::email_enabled(
                pool,
                participant.user_id,
                mlms_notify::kinds::MEETING_REMINDER,
            )
            .await
                && let Err(err) = self
                    .mailer
                    .send_as(mlms_mail::Email {
                        to: participant.email.clone(),
                        subject: subject.clone(),
                        text: body.clone(),
                    }, from)
                    .await
            {
                // Matches process_assignment_reminder's/process_class_reminder's
                // own treatment of their email step: one participant's bad
                // address shouldn't fail the whole job.
                tracing::warn!(
                    user_id = %participant.user_id,
                    display_name = participant.display_name,
                    error = %err,
                    "meeting reminder email failed"
                );
            }
            mlms_notify::notify(
                pool,
                &self.pusher,
                mlms_notify::Notification {
                    user_id: participant.user_id,
                    kind: mlms_notify::kinds::MEETING_REMINDER,
                    title: &subject,
                    body: &body,
                },
            )
            .await;
        }
        Ok(())
    }

    /// Scans unpaid (`status = 'pending'`) invoices against the organisation's
    /// `fee_reminder_settings` in the organisation's local timezone and enqueues
    /// at most one reminder job per invoice per local calendar day.
    async fn schedule_fee_reminders(&self, pool: &PgPool, timezone: &str) -> anyhow::Result<()> {
        #[derive(sqlx::FromRow)]
        struct SettingsRow {
            enabled: bool,
            days_before_due: Vec<i32>,
            remind_overdue_every_days: i32,
        }
        let settings: Option<SettingsRow> = sqlx::query_as(
            "SELECT enabled, days_before_due, remind_overdue_every_days \
             FROM fee_reminder_settings WHERE singleton",
        )
        .fetch_optional(pool)
        .await?;
        let Some(settings) = settings.filter(|s| s.enabled) else {
            return Ok(());
        };

        #[derive(sqlx::FromRow)]
        struct DueInvoiceRow {
            id: Uuid,
            today: String,
            overdue_days: i32,
        }
        let due: Vec<DueInvoiceRow> = sqlx::query_as(
            "WITH local_day AS (SELECT (now() AT TIME ZONE $1)::date AS today) \
             SELECT i.id, ld.today::text AS today, (ld.today - i.due_on)::int AS overdue_days \
             FROM invoices i CROSS JOIN local_day ld \
             WHERE i.status = 'pending' \
               AND ( \
                   (i.due_on - ld.today)::int = ANY($2) \
                   OR (i.due_on < ld.today AND ((ld.today - i.due_on)::int % $3) = 0) \
               )",
        )
        .bind(timezone)
        .bind(&settings.days_before_due)
        .bind(settings.remind_overdue_every_days)
        .fetch_all(pool)
        .await?;

        for invoice in due {
            let dedup_key = format!("{}:{}", invoice.id, invoice.today);
            mlms_jobs::enqueue(
                pool,
                FEE_REMINDER,
                json!({
                    "invoice_id": invoice.id,
                    "overdue_days": invoice.overdue_days,
                }),
                Some(&dedup_key),
            )
            .await?;
        }
        Ok(())
    }

    async fn process_fee_reminder(
        &self,
        pool: &PgPool,
        job: &mlms_jobs::Job,
        from: Option<&str>,
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Payload {
            invoice_id: Uuid,
            overdue_days: i32,
        }
        let payload: Payload = serde_json::from_value(job.payload.clone())?;

        #[derive(sqlx::FromRow)]
        struct InvoiceRow {
            student_user_id: Uuid,
            student_name: String,
            description: String,
            amount: String,
            due_on: String,
            status: String,
        }
        let invoice: Option<InvoiceRow> = sqlx::query_as(
            "SELECT i.student_user_id, u.display_name AS student_name, \
             i.description, i.amount::text AS amount, \
             to_char(i.due_on, 'YYYY-MM-DD') AS due_on, i.status \
             FROM invoices i \
             JOIN users u ON u.id = i.student_user_id \
             WHERE i.id = $1",
        )
        .bind(payload.invoice_id)
        .fetch_optional(pool)
        .await?;
        let Some(invoice) = invoice.filter(|row| row.status == "pending") else {
            return Ok(());
        };

        #[derive(sqlx::FromRow)]
        struct RecipientRow {
            user_id: Uuid,
            email: Option<String>,
            display_name: String,
        }
        let recipients: Vec<RecipientRow> = sqlx::query_as(
            "SELECT u.id AS user_id, u.email, u.display_name \
             FROM users u \
             WHERE u.status = 'active' \
               AND ( \
                   u.id = $1 \
                   OR u.id IN ( \
                       SELECT sg.guardian_user_id FROM student_guardians sg \
                       WHERE sg.student_user_id = $1 \
                   ) \
               )",
        )
        .bind(invoice.student_user_id)
        .fetch_all(pool)
        .await?;

        let (subject, body) = if payload.overdue_days > 0 {
            (
                format!("Overdue fee invoice: {}", invoice.description),
                format!(
                    "Fee invoice \"{}\" for {} (amount {}) was due on {} ({} day(s) overdue).",
                    invoice.description,
                    invoice.student_name,
                    invoice.amount,
                    invoice.due_on,
                    payload.overdue_days
                ),
            )
        } else if payload.overdue_days == 0 {
            (
                format!("Fee invoice due today: {}", invoice.description),
                format!(
                    "Fee invoice \"{}\" for {} (amount {}) is due today ({}).",
                    invoice.description, invoice.student_name, invoice.amount, invoice.due_on
                ),
            )
        } else {
            let days_until = -payload.overdue_days;
            (
                format!("Upcoming fee invoice: {}", invoice.description),
                format!(
                    "Fee invoice \"{}\" for {} (amount {}) is due on {} (in {} day(s)).",
                    invoice.description,
                    invoice.student_name,
                    invoice.amount,
                    invoice.due_on,
                    days_until
                ),
            )
        };

        for recipient in recipients {
            if let Some(email) = recipient.email.as_deref()
                && mlms_notify::email_enabled(
                    pool,
                    recipient.user_id,
                    mlms_notify::kinds::FEE_REMINDER,
                )
                .await
                && let Err(err) = self
                    .mailer
                    .send_as(mlms_mail::Email {
                        to: email.to_owned(),
                        subject: subject.clone(),
                        text: body.clone(),
                    }, from)
                    .await
            {
                tracing::warn!(
                    user_id = %recipient.user_id,
                    display_name = recipient.display_name,
                    error = %err,
                    "fee reminder email failed"
                );
            }
            mlms_notify::notify(
                pool,
                &self.pusher,
                mlms_notify::Notification {
                    user_id: recipient.user_id,
                    kind: mlms_notify::kinds::FEE_REMINDER,
                    title: &subject,
                    body: &body,
                },
            )
            .await;
            mlms_notify::messaging::dispatch_to_user_phone(
                &self.http,
                pool,
                &self.secrets,
                recipient.user_id,
                &body,
            )
            .await;
        }
        Ok(())
    }

    async fn process_webhook_delivery(
        &self,
        pool: &PgPool,
        job: &mlms_jobs::Job,
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Payload {
            endpoint_id: Uuid,
            event_type: String,
            payload: serde_json::Value,
        }
        let payload: Payload = serde_json::from_value(job.payload.clone())?;

        let endpoint: Option<(String, String, bool)> = sqlx::query_as(
            "SELECT url, secret, active FROM webhook_endpoints WHERE id = $1",
        )
        .bind(payload.endpoint_id)
        .fetch_optional(pool)
        .await?;
        let Some((url, secret, active)) = endpoint else {
            return Ok(());
        };
        if !active {
            return Ok(());
        }

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let body = serde_json::to_vec(&json!({
            "event": payload.event_type,
            "timestamp": timestamp,
            "data": payload.payload,
        }))?;
        let signature = sign_webhook_payload(&secret, timestamp, &body);

        let response = self
            .http
            .post(&url)
            .header("Content-Type", "application/json")
            .header("X-MLMS-Event", &payload.event_type)
            .header("X-MLMS-Timestamp", timestamp.to_string())
            .header("X-MLMS-Signature", format!("sha256={signature}"))
            .body(body)
            .send()
            .await;

        let delivery_id = mlms_core::new_id();
        match response {
            Ok(resp) => {
                let status = resp.status();
                let status_code = i32::from(status.as_u16());
                let resp_text = resp.text().await.unwrap_or_default();
                let truncated: String = resp_text.chars().take(1000).collect();
                let succeeded = status.is_success();
                sqlx::query(
                    "INSERT INTO webhook_deliveries \
                        (id, endpoint_id, event_type, payload, status_code, response_body, attempt, succeeded, error) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                )
                .bind(delivery_id)
                .bind(payload.endpoint_id)
                .bind(&payload.event_type)
                .bind(&payload.payload)
                .bind(status_code)
                .bind(&truncated)
                .bind(job.attempts)
                .bind(succeeded)
                .bind(if succeeded {
                    None
                } else {
                    Some(format!("HTTP {status_code}"))
                })
                .execute(pool)
                .await?;
                if !succeeded {
                    anyhow::bail!("webhook endpoint returned HTTP {status_code}");
                }
                Ok(())
            }
            Err(err) => {
                let err_msg = err.to_string();
                sqlx::query(
                    "INSERT INTO webhook_deliveries \
                        (id, endpoint_id, event_type, payload, attempt, succeeded, error) \
                     VALUES ($1, $2, $3, $4, $5, false, $6)",
                )
                .bind(delivery_id)
                .bind(payload.endpoint_id)
                .bind(&payload.event_type)
                .bind(&payload.payload)
                .bind(job.attempts)
                .bind(&err_msg)
                .execute(pool)
                .await?;
                Err(err.into())
            }
        }
    }

    /// Rechecks every active/suspended tenant whose migration status
    /// hasn't been (re)checked within `migration_check_interval` (or has
    /// never been checked at all), so
    /// `platform-api::migrations.rs`'s dashboard can read a cached result
    /// per tenant instead of opening a connection to every tenant database
    /// on every request.
    async fn check_tenant_migrations(&self) -> anyhow::Result<()> {
        let interval_secs = self.migration_check_interval.as_secs_f64();
        let due: Vec<Uuid> = sqlx::query_scalar(
            "SELECT o.id FROM organizations o \
             LEFT JOIN tenant_migration_status s ON s.organization_id = o.id \
             WHERE o.status IN ('active', 'suspended') \
               AND (s.checked_at IS NULL OR s.checked_at < now() - make_interval(secs => $1))",
        )
        .bind(interval_secs)
        .fetch_all(&self.control)
        .await?;
        for tenant_id in due {
            self.check_one_tenant_migration_status(tenant_id).await;
        }
        Ok(())
    }

    /// Checks one tenant's database against `mlms_db::TENANT_MIGRATOR`'s
    /// known migrations and upserts the result into
    /// `tenant_migration_status`. Writes nothing at all when the tenant has
    /// no allocated database yet -- `TenantRegistry::pool` fails only for
    /// that reason, and a tenant that's simply not provisioned should never
    /// look like a reachability failure (`migrations.rs`'s own
    /// `tenants_not_provisioned` vs `tenants_unreachable` distinction reads
    /// this: a missing row means the former, `reachable = false` the
    /// latter). A failed check never overwrites the last known-good
    /// `pending` list -- only `reachable`/`checked_at` change then -- so a
    /// transient outage doesn't erase real data (see the `COALESCE` below).
    async fn check_one_tenant_migration_status(&self, tenant_id: Uuid) {
        let Ok(pool) = self.registry.pool(TenantId::from_uuid(tenant_id)).await else {
            return;
        };
        let applied: Result<Vec<i64>, _> = sqlx::query_scalar(
            "SELECT version FROM _sqlx_migrations WHERE success ORDER BY version",
        )
        .fetch_all(&pool)
        .await;
        let (reachable, pending) = match applied {
            Ok(applied) => {
                let pending: Vec<serde_json::Value> = mlms_db::TENANT_MIGRATOR
                    .migrations
                    .iter()
                    .filter(|m| !applied.contains(&m.version))
                    .map(|m| json!({ "version": m.version, "description": m.description.as_ref() }))
                    .collect();
                (true, Some(json!(pending)))
            }
            Err(_) => (false, None),
        };
        if let Err(err) = sqlx::query(
            "INSERT INTO tenant_migration_status (organization_id, reachable, pending, checked_at) \
             VALUES ($1, $2, $3, now()) \
             ON CONFLICT (organization_id) DO UPDATE SET \
               reachable = EXCLUDED.reachable, \
               pending = COALESCE(EXCLUDED.pending, tenant_migration_status.pending), \
               checked_at = EXCLUDED.checked_at",
        )
        .bind(tenant_id)
        .bind(reachable)
        .bind(pending)
        .execute(&self.control)
        .await
        {
            tracing::error!(%tenant_id, "recording tenant migration status failed: {err:#}");
        }
    }

    /// Transcodes one `file` lesson's uploaded video to HLS, writing the result to `lesson_video_transcodes`. `content.rs` never
    /// gets a confirm callback for the client's own direct-to-bucket
    /// upload, so this checks the object actually exists first and defers
    /// without spending the job's failure budget until the upload URL expires.
    ///
    /// The real `ffmpeg` invocation below is not covered by the automated
    /// tests, which run without `ffmpeg`. Every deployment that hasn't set `transcode.ffmpeg_path` gets a
    /// `failed` status with a clear reason instead of a hung `pending` one.
    /// HLS objects stay private. The tenant API rewrites the manifest's
    /// relative segment paths to a capability URL and redirects each segment
    /// request to its own short-lived presigned object URL.
    async fn process_video_transcode(
        &self,
        pool: &PgPool,
        tenant_id: Uuid,
        job: &mlms_jobs::Job,
    ) -> anyhow::Result<TranscodeDisposition> {
        #[derive(Deserialize)]
        struct Payload {
            lesson_id: Uuid,
        }
        let payload: Payload = serde_json::from_value(job.payload.clone())?;

        #[derive(sqlx::FromRow)]
        struct LessonRow {
            section_id: Uuid,
            storage_key: Option<String>,
            upload_expired: bool,
        }
        let lesson: Option<LessonRow> = sqlx::query_as(
            "SELECT m.section_id, l.storage_key, \
                    l.created_at + make_interval(secs => $2) <= now() AS upload_expired \
             FROM lessons l JOIN course_modules m ON m.id = l.module_id \
             WHERE l.id = $1 AND l.kind = 'file'",
        )
        .bind(payload.lesson_id)
        .bind(VIDEO_UPLOAD_TTL_SECS)
        .fetch_optional(pool)
        .await?;
        // Deleted since it was scheduled: nothing left to transcode.
        let Some(lesson) = lesson else {
            return Ok(TranscodeDisposition::Complete);
        };
        let Some(key) = lesson.storage_key else {
            return Ok(TranscodeDisposition::Complete);
        };

        let bucket = mlms_storage::tenant_bucket_name(
            &self.object_storage.bucket_prefix,
            TenantId::from_uuid(tenant_id),
        );

        if !mlms_storage::object_exists(&self.storage, &bucket, &key).await? {
            if lesson.upload_expired {
                self.record_transcode_failure(
                    pool,
                    payload.lesson_id,
                    "source video was not uploaded before its upload URL expired",
                )
                .await;
                return Ok(TranscodeDisposition::Complete);
            }
            mlms_jobs::defer(
                pool,
                job.id,
                VIDEO_UPLOAD_RETRY_SECS,
                &format!("source video not yet uploaded: {bucket}/{key}"),
            )
            .await?;
            return Ok(TranscodeDisposition::Deferred);
        }

        let Some(ffmpeg_path) = &self.ffmpeg_path else {
            self.record_transcode_failure(
                pool,
                payload.lesson_id,
                "ffmpeg is not configured for this deployment (transcode.ffmpeg_path)",
            )
            .await;
            return Ok(TranscodeDisposition::Complete);
        };
        if std::process::Command::new(ffmpeg_path)
            .arg("-version")
            .output()
            .is_err()
        {
            self.record_transcode_failure(
                pool,
                payload.lesson_id,
                "the configured ffmpeg binary could not be run",
            )
            .await;
            return Ok(TranscodeDisposition::Complete);
        }

        let source_url =
            mlms_storage::presign_download(&self.storage, &bucket, &key, Duration::from_secs(600))
                .await?;

        let workdir = std::env::temp_dir().join(format!("mlms-transcode-{}", mlms_core::new_id()));
        std::fs::create_dir_all(&workdir)?;
        let manifest_path = workdir.join("index.m3u8");
        let ffmpeg_result = std::process::Command::new(ffmpeg_path)
            .args([
                "-y",
                "-i",
                &source_url,
                "-c:v",
                "h264",
                "-c:a",
                "aac",
                "-hls_time",
                "6",
                "-hls_playlist_type",
                "vod",
                "-f",
                "hls",
            ])
            .arg(&manifest_path)
            .status();
        let succeeded = matches!(ffmpeg_result, Ok(status) if status.success());
        if !succeeded {
            let _ = std::fs::remove_dir_all(&workdir);
            self.record_transcode_failure(
                pool,
                payload.lesson_id,
                "ffmpeg exited without producing an HLS manifest",
            )
            .await;
            return Ok(TranscodeDisposition::Complete);
        }

        let hls_prefix = format!(
            "sections/{}/content/{}/hls/",
            lesson.section_id, payload.lesson_id
        );
        let mut manifest_key = None;
        for entry in std::fs::read_dir(&workdir)? {
            let path = entry?.path();
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let content_type = if file_name.ends_with(".m3u8") {
                "application/vnd.apple.mpegurl"
            } else {
                "video/mp2t"
            };
            let dest_key = format!("{hls_prefix}{file_name}");
            mlms_storage::upload_file(&self.storage, &bucket, &dest_key, &path, content_type)
                .await?;
            if file_name.ends_with(".m3u8") {
                manifest_key = Some(dest_key);
            }
        }
        let _ = std::fs::remove_dir_all(&workdir);

        let Some(manifest_key) = manifest_key else {
            self.record_transcode_failure(
                pool,
                payload.lesson_id,
                "ffmpeg produced no .m3u8 manifest",
            )
            .await;
            return Ok(TranscodeDisposition::Complete);
        };
        sqlx::query(
            "UPDATE lesson_video_transcodes SET status = 'ready', manifest_key = $2, \
             error = NULL, updated_at = now() WHERE lesson_id = $1",
        )
        .bind(payload.lesson_id)
        .bind(&manifest_key)
        .execute(pool)
        .await?;
        Ok(TranscodeDisposition::Complete)
    }

    async fn record_transcode_failure(&self, pool: &PgPool, lesson_id: Uuid, error: &str) {
        if let Err(err) = sqlx::query(
            "UPDATE lesson_video_transcodes SET status = 'failed', error = $2, updated_at = now() \
             WHERE lesson_id = $1",
        )
        .bind(lesson_id)
        .bind(error)
        .execute(pool)
        .await
        {
            tracing::error!(%lesson_id, "recording transcode failure failed: {err:#}");
        }
    }

    async fn process_live_recording(
        &self,
        pool: &PgPool,
        tenant_id: Uuid,
        job: &mlms_jobs::Job,
    ) -> anyhow::Result<()> {
        let session_id: Uuid = job
            .payload
            .get("session_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("live_recording job missing session_id"))?
            .parse()?;

        let Some(ffmpeg_path) = self.ffmpeg_path.as_deref() else {
            sqlx::query(
                "UPDATE live_session_recordings \
                 SET status = 'failed', error = 'ffmpeg is not configured', updated_at = now() \
                 WHERE session_id = $1",
            )
            .bind(session_id)
            .execute(pool)
            .await?;
            return Ok(());
        };

        let bucket = mlms_storage::tenant_bucket_name(
            &self.object_storage.bucket_prefix,
            TenantId::from_uuid(tenant_id),
        );

        sqlx::query(
            "UPDATE live_session_recordings \
             SET status = 'recording', started_at = COALESCE(started_at, now()), updated_at = now() \
             WHERE session_id = $1",
        )
        .bind(session_id)
        .execute(pool)
        .await?;

        match recorder::record_session(recorder::RecorderParams {
            tenant_id,
            session_id,
            signalling_url: &self.signalling_url,
            room_tokens: &self.room_tokens,
            ffmpeg_path,
            storage: &self.storage,
            bucket: &bucket,
        })
        .await
        {
            Ok(outcome) => {
                sqlx::query(
                    "UPDATE live_session_recordings \
                     SET status = 'ready', manifest_key = $2, duration_secs = $3, \
                         error = NULL, completed_at = now(), updated_at = now() \
                     WHERE session_id = $1",
                )
                .bind(session_id)
                .bind(&outcome.manifest_key)
                .bind(outcome.duration_secs)
                .execute(pool)
                .await?;
                tracing::info!(
                    %tenant_id,
                    %session_id,
                    manifest_key = %outcome.manifest_key,
                    duration_secs = outcome.duration_secs,
                    "live recording completed and uploaded"
                );
            }
            Err(err) => {
                let message = err.to_string();
                sqlx::query(
                    "UPDATE live_session_recordings \
                     SET status = 'failed', error = $2, updated_at = now() \
                     WHERE session_id = $1",
                )
                .bind(session_id)
                .bind(&message)
                .execute(pool)
                .await?;
                tracing::error!(%tenant_id, %session_id, error = %message, "live recording failed");
            }
        }
        Ok(())
    }
}

enum TranscodeDisposition {
    Complete,
    Deferred,
}

/// Computes the hex-encoded HMAC-SHA256 signature of `"{timestamp}.{body}"`
/// using `secret`.
pub fn sign_webhook_payload(secret: &str, timestamp: i64, body: &[u8]) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;

    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return String::new();
    };
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    let tag = mac.finalize().into_bytes();
    let mut out = String::with_capacity(tag.len() * 2);
    for b in tag {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod webhook_tests {
    use super::*;

    #[test]
    fn webhook_hmac_signature_is_deterministic_hex() {
        let sig1 = sign_webhook_payload("super-secret", 1_700_000_000, br#"{"event":"invoice.paid"}"#);
        let sig2 = sign_webhook_payload("super-secret", 1_700_000_000, br#"{"event":"invoice.paid"}"#);
        let sig_other = sign_webhook_payload("other-secret", 1_700_000_000, br#"{"event":"invoice.paid"}"#);
        assert_eq!(sig1.len(), 64);
        assert_eq!(sig1, sig2);
        assert_ne!(sig1, sig_other);
    }
}

