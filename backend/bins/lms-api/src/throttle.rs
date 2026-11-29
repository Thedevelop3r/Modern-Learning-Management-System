//! Sign-in limits (PLAN.md §8): per-client-IP request limits, and a
//! lockout with backoff for a login name after repeated failed attempts.
//!
//! The lockout is keyed by the login name as typed (normalised), whether or
//! not an account has it, so being locked reveals nothing about which accounts
//! exist. It lives in the tenant database, so it holds across replicas.

use mlms_config::RateLimitSettings;
use mlms_http_common::ApiError;
use mlms_http_common::rate_limit::RateLimiter;
use sqlx::PgPool;
use uuid::Uuid;

pub struct Limits {
    /// Sign-ins and password changes per client IP.
    pub login: RateLimiter,
    /// Refresh token exchanges per client IP.
    pub refresh: RateLimiter,
    /// Public admissions applications, and documents attached to them, per
    /// client IP.
    pub applications: RateLimiter,
    lockout: RateLimitSettings,
}

impl Limits {
    pub fn from_settings(settings: &RateLimitSettings) -> Self {
        Self {
            login: RateLimiter::per_minute(
                "login",
                settings.login_per_minute,
                "Too many sign-in attempts from this network. Try again shortly.",
            ),
            refresh: RateLimiter::per_minute(
                "refresh",
                settings.refresh_per_minute,
                "Too many requests from this network. Try again shortly.",
            ),
            applications: RateLimiter::per_hour(
                "applications",
                settings.applications_per_hour,
                "Too many applications submitted from this network. Try again later.",
            ),
            lockout: settings.clone(),
        }
    }
}

/// The lockout key for password checks of a signed-in user (password change).
/// Login names can't collide with it: usernames have no `:` and emails have `@`.
pub fn user_key(user_id: Uuid) -> String {
    format!("id:{user_id}")
}

/// Refuses a login name that is locked.
pub async fn check_lockout(db: &PgPool, key: &str) -> Result<(), ApiError> {
    let remaining: Option<f64> = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM locked_until - now())::float8 FROM login_throttles \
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
pub async fn record_failure(db: &PgPool, limits: &Limits, key: &str) -> Result<(), ApiError> {
    let policy = &limits.lockout;
    let failures: i32 = sqlx::query_scalar(
        "INSERT INTO login_throttles (login, failures, last_failure_at) VALUES ($1, 1, now()) \
         ON CONFLICT (login) DO UPDATE SET \
             failures = CASE \
                 WHEN login_throttles.last_failure_at <= now() - make_interval(secs => $2) THEN 1 \
                 ELSE login_throttles.failures + 1 END, \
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
        "UPDATE login_throttles SET locked_until = now() + make_interval(secs => $2) \
         WHERE login = $1",
    )
    .bind(key)
    .bind(lock_secs as f64)
    .execute(db)
    .await?;
    tracing::warn!(
        failures,
        lock_secs,
        "sign-in locked after repeated failures"
    );

    // Lockouts are rare, so tidy up stale rows here rather than on a schedule.
    sqlx::query(
        "DELETE FROM login_throttles WHERE last_failure_at < now() - interval '1 day' \
         AND (locked_until IS NULL OR locked_until < now())",
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Forgets failures after a successful password check.
pub async fn clear(db: &PgPool, key: &str) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM login_throttles WHERE login = $1")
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
        assert_eq!(lockout_secs(8, &policy), 480);
        assert_eq!(lockout_secs(9, &policy), 900);
        assert_eq!(lockout_secs(500, &policy), 900);
        assert_eq!(lockout_secs(1, &policy), 60);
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

        let ApiError::TooManyRequests {
            detail,
            retry_after_secs,
        } = locked(0.01)
        else {
            panic!("expected 429");
        };
        assert_eq!(retry_after_secs, 1);
        assert!(detail.contains("a minute"));

        let ApiError::TooManyRequests { detail, .. } = locked(601.0) else {
            panic!("expected 429");
        };
        assert!(detail.contains("11 minutes"), "{detail}");
    }

    #[test]
    fn user_keys_cannot_be_login_names() {
        let key = user_key(Uuid::nil());
        assert!(key.contains(':') && !key.contains('@'));
    }
}
