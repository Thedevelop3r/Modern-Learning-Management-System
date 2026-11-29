//! Platform staff sign-in lockout (PLAN.md §8), the same scheme as
//! `lms-api`'s tenant `login_throttles` but against the control database.

use mlms_config::RateLimitSettings;
use mlms_http_common::ApiError;
use sqlx::PgPool;

/// Refuses a login name that is locked.
pub async fn check_lockout(db: &PgPool, key: &str) -> Result<(), ApiError> {
    let remaining: Option<f64> = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM locked_until - now())::float8 FROM platform_login_throttles \
         WHERE login = $1 AND locked_until > now()",
    )
    .bind(key)
    .fetch_optional(db)
    .await?;
    match remaining {
        Some(secs) => Err(locked(secs)),
        None => Ok(()),
    }
}

/// Counts a failed attempt; from the threshold on, locks the login name for a
/// period that doubles with every further failure.
pub async fn record_failure(
    db: &PgPool,
    policy: &RateLimitSettings,
    key: &str,
) -> Result<(), ApiError> {
    let failures: i32 = sqlx::query_scalar(
        "INSERT INTO platform_login_throttles (login, failures, last_failure_at) \
         VALUES ($1, 1, now()) \
         ON CONFLICT (login) DO UPDATE SET \
             failures = CASE \
                 WHEN platform_login_throttles.last_failure_at <= now() - make_interval(secs => $2) THEN 1 \
                 ELSE platform_login_throttles.failures + 1 END, \
             last_failure_at = now() \
         RETURNING failures",
    )
    .bind(key)
    .bind(policy.lockout_window_secs as f64)
    .fetch_one(db)
    .await?;
    if failures < policy.lockout_threshold {
        return Ok(());
    }

    let lock_secs = lockout_secs(failures, policy);
    sqlx::query(
        "UPDATE platform_login_throttles SET locked_until = now() + make_interval(secs => $2) \
         WHERE login = $1",
    )
    .bind(key)
    .bind(lock_secs as f64)
    .execute(db)
    .await?;
    tracing::warn!(
        failures,
        lock_secs,
        "platform staff sign-in locked after repeated failures"
    );

    sqlx::query(
        "DELETE FROM platform_login_throttles WHERE last_failure_at < now() - interval '1 day' \
         AND (locked_until IS NULL OR locked_until < now())",
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Forgets failures after a successful password check.
pub async fn clear(db: &PgPool, key: &str) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM platform_login_throttles WHERE login = $1")
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}

fn lockout_secs(failures: i32, policy: &RateLimitSettings) -> u64 {
    let doublings = u32::try_from(failures - policy.lockout_threshold)
        .unwrap_or(0)
        .min(20);
    policy
        .lockout_base_secs
        .saturating_mul(1 << doublings)
        .min(policy.lockout_max_secs)
}

fn locked(remaining_secs: f64) -> ApiError {
    let retry_after_secs = remaining_secs.ceil().max(1.0) as u64;
    let minutes = retry_after_secs.div_ceil(60);
    let when = if minutes == 1 {
        "a minute".to_owned()
    } else {
        format!("{minutes} minutes")
    };
    ApiError::TooManyRequests {
        detail: format!("Too many failed sign-in attempts. Try again in {when}."),
        retry_after_secs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockout_doubles_up_to_the_maximum() {
        let policy = mlms_config::Settings::defaults(0).rate_limits;
        assert_eq!(lockout_secs(5, &policy), 60);
        assert_eq!(lockout_secs(6, &policy), 120);
        assert_eq!(lockout_secs(9, &policy), 900);
        assert_eq!(lockout_secs(500, &policy), 900);
    }

    #[test]
    fn locked_error_rounds_up() {
        let ApiError::TooManyRequests {
            detail,
            retry_after_secs,
        } = locked(59.2)
        else {
            panic!("expected 429");
        };
        assert_eq!(retry_after_secs, 60);
        assert!(detail.contains("a minute"), "{detail}");
    }
}
