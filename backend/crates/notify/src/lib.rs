//! Records an in-app notification and pushes it to every device its
//! recipient has registered, in one call — the "in-app + push" two-thirds
//! of PLAN.md §6's three-channel bullet ("in-app + email + push").
//! Email is each caller's own separate step, same as it's always been:
//! `announcements.rs` sends its own, and `bins/workers`' assignment
//! reminders send their own.
//!
//! Previously this was `lms-api`'s own private `push::notify_user`, doing
//! only the push half; generalised into its own crate once `bins/workers`
//! needed the exact same "push to every device" logic for a second caller,
//! and given an in-app row to write at the same time.
//!
//! Notification preferences (PLAN.md §6): every
//! notification now names its own [`kinds`], and a recipient may opt out
//! of the email or push channel per kind (`notification_preferences`, a
//! tenant table this crate queries directly the same way it already
//! queries `device_registrations` without owning either migration). The
//! in-app channel is never gated — it's this project's own "read them
//! back" record of truth, not a channel a user can turn off. No stored
//! preference row means both channels are on, the default every user
//! starts with.

pub mod messaging;

use mlms_core::new_id;
use mlms_push::{Platform, PushMessage, PushOutcome, Pusher};
use sqlx::PgPool;
use uuid::Uuid;

/// The fixed catalogue of notification kinds a preference can be set for —
/// every `mlms_notify::notify` caller in this workspace names one of these.
pub mod kinds {
    pub const ANNOUNCEMENT: &str = "announcement";
    pub const ABSENCE_ALERT: &str = "absence_alert";
    pub const LEAVE_DECISION: &str = "leave_decision";
    pub const ASSIGNMENT_REMINDER: &str = "assignment_reminder";
    pub const CLASS_REMINDER: &str = "class_reminder";
    pub const MESSAGE: &str = "message";
    /// A meeting the recipient is invited to starts soon.
    pub const MEETING_REMINDER: &str = "meeting_reminder";
    /// An unpaid fee invoice is due soon or overdue.
    pub const FEE_REMINDER: &str = "fee_reminder";

    pub const ALL: [&str; 8] = [
        ANNOUNCEMENT,
        ABSENCE_ALERT,
        LEAVE_DECISION,
        ASSIGNMENT_REMINDER,
        CLASS_REMINDER,
        MESSAGE,
        MEETING_REMINDER,
        FEE_REMINDER,
    ];

    pub fn is_known(kind: &str) -> bool {
        ALL.contains(&kind)
    }
}

pub struct Notification<'a> {
    pub user_id: Uuid,
    /// One of [`kinds::ALL`] — gates the push channel here, and is meant
    /// to gate the caller's own email send too (see [`email_enabled`]).
    pub kind: &'a str,
    pub title: &'a str,
    pub body: &'a str,
}

/// Whether `user_id` still wants their `kind` notifications by email — no
/// stored preference means yes. Callers that send their own email (this
/// crate never does) check this before sending.
pub async fn email_enabled(pool: &PgPool, user_id: Uuid, kind: &str) -> bool {
    channel_enabled(pool, user_id, kind, "email").await
}

async fn push_enabled(pool: &PgPool, user_id: Uuid, kind: &str) -> bool {
    channel_enabled(pool, user_id, kind, "push").await
}

async fn channel_enabled(pool: &PgPool, user_id: Uuid, kind: &str, column: &str) -> bool {
    let row: Result<Option<bool>, sqlx::Error> = match column {
        "email" => {
            sqlx::query_scalar(
                "SELECT email FROM notification_preferences WHERE user_id = $1 AND kind = $2",
            )
            .bind(user_id)
            .bind(kind)
            .fetch_optional(pool)
            .await
        }
        _ => {
            sqlx::query_scalar(
                "SELECT push FROM notification_preferences WHERE user_id = $1 AND kind = $2",
            )
            .bind(user_id)
            .bind(kind)
            .fetch_optional(pool)
            .await
        }
    };
    match row {
        Ok(value) => value.unwrap_or(true),
        Err(err) => {
            tracing::warn!(error = %err, column, "looking up a notification preference failed");
            true
        }
    }
}

/// Inserts the in-app row unconditionally, then — only if `user_id` hasn't
/// opted their `kind` out of push — pushes to every device they've
/// registered. Errors are logged, not propagated — matches every other
/// notification step in this codebase: a notification failing shouldn't
/// fail the request or job that triggered it.
pub async fn notify(pool: &PgPool, pusher: &Pusher, notification: Notification<'_>) {
    if let Err(err) =
        sqlx::query("INSERT INTO notifications (id, user_id, title, body) VALUES ($1, $2, $3, $4)")
            .bind(new_id())
            .bind(notification.user_id)
            .bind(notification.title)
            .bind(notification.body)
            .execute(pool)
            .await
    {
        tracing::warn!(error = %err, "recording in-app notification failed");
    }

    if !push_enabled(pool, notification.user_id, notification.kind).await {
        return;
    }

    let tokens: Vec<(String, String)> =
        match sqlx::query_as("SELECT token, platform FROM device_registrations WHERE user_id = $1")
            .bind(notification.user_id)
            .fetch_all(pool)
            .await
        {
            Ok(rows) => rows,
            Err(err) => {
                tracing::warn!(error = %err, "looking up device tokens failed");
                return;
            }
        };
    for (token, platform) in tokens {
        let Some(platform) = Platform::parse(&platform) else {
            continue;
        };
        let outcome = pusher
            .send(PushMessage {
                token: token.clone(),
                title: notification.title.to_owned(),
                body: notification.body.to_owned(),
                platform,
            })
            .await;
        // The provider says this token will never work again (uninstalled,
        // or the device unregistered for remote notifications) -- drop the
        // registration rather than keep pushing to it forever.
        if outcome == PushOutcome::InvalidToken
            && let Err(err) = sqlx::query("DELETE FROM device_registrations WHERE token = $1")
                .bind(&token)
                .execute(pool)
                .await
        {
            tracing::warn!(error = %err, "removing an invalid device registration failed");
        }
    }
}
