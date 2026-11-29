//! A generic, per-database background job queue (PLAN.md §4): enqueue,
//! claim-with-lease, complete, and retry-with-backoff. The same
//! `FOR UPDATE SKIP LOCKED` claiming pattern `provisioner`'s own
//! `provisioning_jobs` queue already used — generalised here so
//! `bins/workers` (and any future job kind) doesn't reinvent it.
//!
//! Nothing here is tenant-aware: it works against whichever `PgPool` the
//! caller hands it, as long as that database has run the `jobs` tenant
//! migration. A caller processing many tenants (as `bins/workers` does)
//! calls these functions once per tenant pool.

use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

/// A claimed job, locked to this worker until [`complete`] or
/// [`record_failure`] releases it (or its lease expires and another worker
/// picks it up — see [`claim_next`]).
#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub kind: String,
    pub payload: Value,
    pub attempts: i32,
}

/// A job that fails this many times is marked `failed` permanently rather
/// than retried again.
const MAX_ATTEMPTS: i32 = 5;
/// Retry backoff caps here, same as the provisioner's own queue.
const MAX_BACKOFF_SECS: f64 = 300.0;
/// How long a claimed job is presumed to still be running before another
/// worker may re-claim it — a crashed worker's stale lock, not a normal
/// per-job timeout.
const LEASE_SECS: f64 = 300.0;

#[derive(Debug, thiserror::Error)]
#[error("jobs: {0}")]
pub struct JobsError(String);

impl From<sqlx::Error> for JobsError {
    fn from(err: sqlx::Error) -> Self {
        Self(err.to_string())
    }
}

/// Enqueues a job. `dedupe_key`, when set, is unique per `kind`: enqueuing
/// the same `(kind, dedupe_key)` again is a silent no-op — the schedule
/// that notices "this assignment is due soon" every tick shouldn't
/// double-book a reminder just because it ran again before the first one
/// fired. Returns whether a new row was actually inserted.
pub async fn enqueue(
    pool: &PgPool,
    kind: &str,
    payload: Value,
    dedupe_key: Option<&str>,
) -> Result<bool, JobsError> {
    let id = mlms_core::new_id();
    let row = sqlx::query(
        "INSERT INTO jobs (id, kind, payload, dedupe_key) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING \
         RETURNING id",
    )
    .bind(id)
    .bind(kind)
    .bind(&payload)
    .bind(dedupe_key)
    .fetch_optional(pool)
    .await?;
    Ok(row.is_some())
}

/// Claims the oldest runnable job of `kind`: pending and due, or claimed by
/// a worker whose lease has since expired (it presumably crashed).
pub async fn claim_next(pool: &PgPool, kind: &str) -> Result<Option<Job>, JobsError> {
    let row = sqlx::query(
        "UPDATE jobs \
         SET status = 'running', attempts = attempts + 1, \
             locked_until = now() + make_interval(secs => $2), updated_at = now() \
         WHERE id = ( \
             SELECT id FROM jobs \
             WHERE kind = $1 \
               AND ((status = 'pending' AND run_at <= now()) \
                    OR (status = 'running' AND locked_until < now())) \
             ORDER BY created_at \
             FOR UPDATE SKIP LOCKED \
             LIMIT 1 \
         ) \
         RETURNING id, kind, payload, attempts",
    )
    .bind(kind)
    .bind(LEASE_SECS)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|row| Job {
        id: row.get("id"),
        kind: row.get("kind"),
        payload: row.get("payload"),
        attempts: row.get("attempts"),
    }))
}

/// Marks a claimed job done.
pub async fn complete(pool: &PgPool, job_id: Uuid) -> Result<(), JobsError> {
    sqlx::query(
        "UPDATE jobs SET status = 'succeeded', last_error = NULL, locked_until = NULL, \
         updated_at = now() WHERE id = $1",
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Records a claimed job's failure: permanently `failed` past
/// [`MAX_ATTEMPTS`] attempts, otherwise rescheduled `pending` with
/// exponential backoff (same shape as `provisioner`'s own retry).
pub async fn record_failure(pool: &PgPool, job: &Job, error: &str) -> Result<(), JobsError> {
    if job.attempts >= MAX_ATTEMPTS {
        tracing::error!(
            job_id = %job.id,
            kind = job.kind,
            attempts = job.attempts,
            "job failed permanently: {error}"
        );
        sqlx::query(
            "UPDATE jobs SET status = 'failed', last_error = $2, locked_until = NULL, \
             updated_at = now() WHERE id = $1",
        )
        .bind(job.id)
        .bind(error)
        .execute(pool)
        .await?;
        return Ok(());
    }

    let backoff = backoff_secs(job.attempts);
    tracing::warn!(
        job_id = %job.id,
        kind = job.kind,
        attempts = job.attempts,
        retry_in_secs = backoff,
        "job attempt failed: {error}"
    );
    sqlx::query(
        "UPDATE jobs SET status = 'pending', last_error = $2, locked_until = NULL, \
         run_at = now() + make_interval(secs => $3), updated_at = now() WHERE id = $1",
    )
    .bind(job.id)
    .bind(error)
    .bind(backoff)
    .execute(pool)
    .await?;
    Ok(())
}

/// Reschedules a job without consuming its permanent-failure attempt budget.
pub async fn defer(
    pool: &PgPool,
    job_id: Uuid,
    delay_secs: f64,
    reason: &str,
) -> Result<(), JobsError> {
    sqlx::query(
        "UPDATE jobs SET status = 'pending', attempts = GREATEST(attempts - 1, 0), \
         last_error = $3, locked_until = NULL, \
         run_at = now() + make_interval(secs => $2), updated_at = now() WHERE id = $1",
    )
    .bind(job_id)
    .bind(delay_secs)
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(())
}

fn backoff_secs(attempts: i32) -> f64 {
    let exponent = u32::try_from(attempts).unwrap_or(0).min(16);
    f64::from(2_u32.pow(exponent)).min(MAX_BACKOFF_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_then_caps() {
        assert_eq!(backoff_secs(0), 1.0);
        assert_eq!(backoff_secs(1), 2.0);
        assert_eq!(backoff_secs(2), 4.0);
        assert_eq!(backoff_secs(30), MAX_BACKOFF_SECS);
    }
}
