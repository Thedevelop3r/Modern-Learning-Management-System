//! The mailbox and message store, in one organisation's database.
//!
//! Every function takes the tenant connection and the organisation's mail
//! domain (`crate::mail_domain`). Access control (whose mailbox is whose,
//! who may use a shared one) is the caller's job; these only ever touch
//! the mailbox they're given.

use mlms_core::new_id;
use mlms_mail::{LocalMessage, MailError};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub const MAX_SUBJECT_CHARS: usize = 200;
pub const MAX_BODY_CHARS: usize = 50_000;
/// Across To and Cc together.
pub const MAX_RECIPIENTS: usize = 50;

/// The shared admissions mailbox's local part; anyone with `admissions.review` uses it.
pub const ADMISSIONS: &str = "admissions";
/// The send-only mailbox automatic mail comes from.
pub const NO_REPLY: &str = "no-reply";

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Mailbox {
    pub id: Uuid,
    #[schema(example = "ali.raza@lgs.mail.modernlms.app")]
    pub address: String,
    pub display_name: String,
    /// `personal`, `shared` or `system`.
    pub kind: String,
    /// For a shared mailbox: who may use it.
    pub permission: Option<String>,
    /// For a personal mailbox: whose it is.
    #[serde(skip)]
    pub user_id: Option<Uuid>,
}

const MAILBOX_COLUMNS: &str = "id, address, display_name, kind, permission, user_id";

/// An address's local part made safe: lower-case letters, digits, dots,
/// hyphens and underscores, no leading/trailing/double dots, at most 48
/// characters; `user` when nothing is left.
pub fn local_part(value: &str) -> String {
    let mut out = String::new();
    for c in value.trim().to_lowercase().chars() {
        let c = if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
            c
        } else {
            '.'
        };
        if c == '.' && (out.is_empty() || out.ends_with('.')) {
            continue;
        }
        out.push(c);
        if out.len() >= 48 {
            break;
        }
    }
    let out = out.trim_end_matches('.').to_owned();
    if out.is_empty() {
        "user".to_owned()
    } else {
        out
    }
}

/// Makes sure the organisation's `admissions@` (shared, `admissions.review`)
/// and `no-reply@` (send-only) mailboxes exist.
pub async fn ensure_system_mailboxes(
    conn: &mut PgConnection,
    domain: &str,
    organization: Option<&str>,
) -> Result<(), sqlx::Error> {
    let name = organization.unwrap_or("Admissions");
    for (local, display, kind, permission) in [
        (
            ADMISSIONS,
            format!("{name} Admissions"),
            "shared",
            Some("admissions.review"),
        ),
        (
            NO_REPLY,
            organization.unwrap_or("No reply").to_owned(),
            "system",
            None,
        ),
    ] {
        sqlx::query(
            "INSERT INTO mailboxes (id, address, display_name, kind, permission) \
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (address) DO NOTHING",
        )
        .bind(new_id())
        .bind(format!("{local}@{domain}"))
        .bind(display.trim().chars().take(200).collect::<String>())
        .bind(kind)
        .bind(permission)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub async fn mailbox(conn: &mut PgConnection, id: Uuid) -> Result<Option<Mailbox>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {MAILBOX_COLUMNS} FROM mailboxes WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

pub async fn mailbox_by_address(
    conn: &mut PgConnection,
    address: &str,
) -> Result<Option<Mailbox>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {MAILBOX_COLUMNS} FROM mailboxes WHERE address = $1"
    )))
    .bind(address.trim().to_ascii_lowercase())
    .fetch_optional(&mut *conn)
    .await
}

/// The member's own mailbox; created on first use, at
/// `{username}@{domain}` (else the local part of their sign-in email), with
/// a number added when that's taken.
pub async fn ensure_personal(
    conn: &mut PgConnection,
    user_id: Uuid,
    domain: &str,
) -> Result<Option<Mailbox>, sqlx::Error> {
    if let Some(existing) = personal(conn, user_id).await? {
        return Ok(Some(existing));
    }
    let user: Option<(Option<String>, Option<String>, String)> =
        sqlx::query_as("SELECT username, email, display_name FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((username, email, display_name)) = user else {
        return Ok(None);
    };
    let base = local_part(
        username
            .as_deref()
            .or_else(|| email.as_deref().and_then(|e| e.split('@').next()))
            .unwrap_or(&display_name),
    );
    create_personal(conn, user_id, &base, &display_name, domain).await
}

/// Creates `user_id`'s mailbox at `{base}@{domain}`, or `{base}{n}` when
/// that's taken. Returns the mailbox (an existing one if a race created it).
pub async fn create_personal(
    conn: &mut PgConnection,
    user_id: Uuid,
    base: &str,
    display_name: &str,
    domain: &str,
) -> Result<Option<Mailbox>, sqlx::Error> {
    let base = local_part(base);
    for n in 1..=200 {
        let local = if n == 1 {
            base.clone()
        } else {
            format!("{base}{n}")
        };
        if matches!(local.as_str(), ADMISSIONS | NO_REPLY) {
            continue;
        }
        let inserted = sqlx::query(
            "INSERT INTO mailboxes (id, address, display_name, kind, user_id) \
             VALUES ($1, $2, $3, 'personal', $4) ON CONFLICT DO NOTHING",
        )
        .bind(new_id())
        .bind(format!("{local}@{domain}"))
        .bind(display_name.trim().chars().take(200).collect::<String>())
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
        if inserted.rows_affected() == 1 {
            tracing::info!(%user_id, "LMS mailbox created");
            return personal(conn, user_id).await;
        }
        if let Some(existing) = personal(conn, user_id).await? {
            return Ok(Some(existing));
        }
    }
    Ok(None)
}

pub async fn personal(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<Mailbox>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {MAILBOX_COLUMNS} FROM mailboxes WHERE user_id = $1"
    )))
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await
}

/// The mailbox mail to `address` goes to. A member without a mailbox yet
/// gets one when the address can only be theirs (their username, or their
/// sign-in email's local part, for exactly one active member).
async fn resolve_recipient(
    conn: &mut PgConnection,
    domain: &str,
    address: &str,
) -> Result<Option<Mailbox>, sqlx::Error> {
    let address = address.trim().to_ascii_lowercase();
    if let Some(found) = mailbox_by_address(conn, &address).await? {
        return Ok(Some(found));
    }
    let Some((local, _)) = address.split_once('@') else {
        return Ok(None);
    };
    if matches!(local, ADMISSIONS | NO_REPLY) {
        ensure_system_mailboxes(conn, domain, None).await?;
        return mailbox_by_address(conn, &address).await;
    }
    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT u.id FROM users u WHERE u.status = 'active' \
         AND NOT EXISTS (SELECT 1 FROM mailboxes m WHERE m.user_id = u.id) \
         AND (lower(u.username) = $1 OR split_part(lower(u.email), '@', 1) = $1) LIMIT 2",
    )
    .bind(local)
    .fetch_all(&mut *conn)
    .await?;
    if let [user_id] = candidates[..] {
        let created = ensure_personal(conn, user_id, domain).await?;
        return Ok(created.filter(|m| m.address == address));
    }
    Ok(None)
}

fn clean_list(addresses: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for address in addresses {
        let address = address.trim().to_ascii_lowercase();
        if !address.is_empty() && !out.contains(&address) {
            out.push(address);
        }
    }
    out.truncate(MAX_RECIPIENTS);
    out
}

/// Stores an incoming message in its recipient's inbox. Fails (a bounce)
/// when no mailbox has that address, or it's send-only.
pub async fn deliver(
    conn: &mut PgConnection,
    domain: &str,
    message: &LocalMessage,
) -> Result<(), MailError> {
    let mailbox = resolve_recipient(conn, domain, &message.to)
        .await
        .map_err(MailError::delivery)?
        .ok_or_else(|| MailError::delivery(format!("no mailbox at {}", message.to)))?;
    if mailbox.kind == "system" {
        return Err(MailError::delivery(format!(
            "{} doesn't receive mail",
            mailbox.address
        )));
    }
    let mut to = clean_list(&message.to_addresses);
    if to.is_empty() {
        to.push(mailbox.address.clone());
    }
    sqlx::query(
        "INSERT INTO mail_messages \
         (id, mailbox_id, folder, from_name, from_address, to_addresses, cc_addresses, subject, body) \
         VALUES ($1, $2, 'inbox', $3, $4, $5, $6, $7, $8)",
    )
    .bind(new_id())
    .bind(mailbox.id)
    .bind(message.from_name.as_deref())
    .bind(message.from_address.trim().to_ascii_lowercase())
    .bind(to)
    .bind(clean_list(&message.cc_addresses))
    .bind(message.subject.chars().take(MAX_SUBJECT_CHARS).collect::<String>())
    .bind(message.text.chars().take(MAX_BODY_CHARS).collect::<String>())
    .execute(&mut *conn)
    .await
    .map_err(MailError::delivery)?;
    Ok(())
}

/// One message in a listing: everything but the body.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct MessageSummary {
    pub id: Uuid,
    pub folder: String,
    pub from_name: Option<String>,
    pub from_address: String,
    pub to_addresses: Vec<String>,
    pub cc_addresses: Vec<String>,
    pub subject: String,
    pub snippet: String,
    pub read: bool,
    pub starred: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Message {
    pub id: Uuid,
    pub folder: String,
    pub from_name: Option<String>,
    pub from_address: String,
    pub to_addresses: Vec<String>,
    pub cc_addresses: Vec<String>,
    pub subject: String,
    pub body: String,
    pub in_reply_to: Option<Uuid>,
    pub read: bool,
    pub starred: bool,
    pub created_at: String,
}

const SUMMARY_COLUMNS: &str = "id, folder, from_name, from_address, to_addresses, cc_addresses, \
    subject, left(regexp_replace(body, '\\s+', ' ', 'g'), 140) AS snippet, \
    read_at IS NOT NULL AS read, starred, to_json(created_at) #>> '{}' AS created_at";
const MESSAGE_COLUMNS: &str = "id, folder, from_name, from_address, to_addresses, cc_addresses, \
    subject, body, in_reply_to, read_at IS NOT NULL AS read, starred, \
    to_json(created_at) #>> '{}' AS created_at";

/// What to list.
#[derive(Debug, Clone)]
pub struct ListQuery {
    /// `inbox`, `sent`, `drafts`, `trash`, or `starred` (starred anywhere
    /// but the trash).
    pub folder: String,
    pub search: Option<String>,
    pub unread_only: bool,
    pub before: Option<Uuid>,
    pub limit: i64,
}

pub fn valid_folder(folder: &str) -> bool {
    matches!(folder, "inbox" | "sent" | "drafts" | "trash" | "starred")
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Newest first.
pub async fn list(
    conn: &mut PgConnection,
    mailbox_id: Uuid,
    query: &ListQuery,
) -> Result<Vec<MessageSummary>, sqlx::Error> {
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", escape_like(s)));
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SUMMARY_COLUMNS} FROM mail_messages \
         WHERE mailbox_id = $1 \
           AND (CASE WHEN $2 = 'starred' THEN starred AND folder <> 'trash' ELSE folder = $2 END) \
           AND ($3::text IS NULL OR subject ILIKE $3 OR body ILIKE $3 \
                OR from_address ILIKE $3 OR coalesce(from_name, '') ILIKE $3 \
                OR array_to_string(to_addresses || cc_addresses, ' ') ILIKE $3) \
           AND (NOT $4 OR read_at IS NULL) \
           AND ($5::uuid IS NULL OR (created_at, id) < ( \
                SELECT created_at, id FROM mail_messages WHERE id = $5 AND mailbox_id = $1)) \
         ORDER BY created_at DESC, id DESC LIMIT $6"
    )))
    .bind(mailbox_id)
    .bind(&query.folder)
    .bind(search)
    .bind(query.unread_only)
    .bind(query.before)
    .bind(query.limit.clamp(1, 100))
    .fetch_all(&mut *conn)
    .await
}

pub async fn get(
    conn: &mut PgConnection,
    mailbox_id: Uuid,
    id: Uuid,
) -> Result<Option<Message>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {MESSAGE_COLUMNS} FROM mail_messages WHERE id = $1 AND mailbox_id = $2"
    )))
    .bind(id)
    .bind(mailbox_id)
    .fetch_optional(&mut *conn)
    .await
}

/// The mailbox a message is in, so a caller can check access to it.
pub async fn mailbox_of(conn: &mut PgConnection, id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT mailbox_id FROM mail_messages WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
}

/// Opens a message; an unread one becomes read.
pub async fn read(
    conn: &mut PgConnection,
    mailbox_id: Uuid,
    id: Uuid,
) -> Result<Option<Message>, sqlx::Error> {
    sqlx::query(
        "UPDATE mail_messages SET read_at = now() \
         WHERE id = $1 AND mailbox_id = $2 AND read_at IS NULL",
    )
    .bind(id)
    .bind(mailbox_id)
    .execute(&mut *conn)
    .await?;
    get(conn, mailbox_id, id).await
}

/// A change to one message.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct MessagePatch {
    pub read: Option<bool>,
    pub starred: Option<bool>,
    /// `trash` moves it to the trash; any other folder restores it from
    /// the trash to wherever it came from.
    pub folder: Option<String>,
}

pub async fn update(
    conn: &mut PgConnection,
    mailbox_id: Uuid,
    id: Uuid,
    patch: &MessagePatch,
) -> Result<Option<Message>, sqlx::Error> {
    if get(conn, mailbox_id, id).await?.is_none() {
        return Ok(None);
    }
    if let Some(read) = patch.read {
        sqlx::query(
            "UPDATE mail_messages SET read_at = CASE WHEN $2 THEN coalesce(read_at, now()) END \
             WHERE id = $1",
        )
        .bind(id)
        .bind(read)
        .execute(&mut *conn)
        .await?;
    }
    if let Some(starred) = patch.starred {
        sqlx::query("UPDATE mail_messages SET starred = $2 WHERE id = $1")
            .bind(id)
            .bind(starred)
            .execute(&mut *conn)
            .await?;
    }
    match patch.folder.as_deref() {
        Some("trash") => {
            sqlx::query(
                "UPDATE mail_messages SET previous_folder = folder, folder = 'trash' \
                 WHERE id = $1 AND folder <> 'trash'",
            )
            .bind(id)
            .execute(&mut *conn)
            .await?;
        }
        Some(_) => {
            sqlx::query(
                "UPDATE mail_messages SET folder = previous_folder, previous_folder = NULL \
                 WHERE id = $1 AND folder = 'trash'",
            )
            .bind(id)
            .execute(&mut *conn)
            .await?;
        }
        None => {}
    }
    get(conn, mailbox_id, id).await
}

pub async fn delete(
    conn: &mut PgConnection,
    mailbox_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    let deleted = sqlx::query("DELETE FROM mail_messages WHERE id = $1 AND mailbox_id = $2")
        .bind(id)
        .bind(mailbox_id)
        .execute(&mut *conn)
        .await?;
    Ok(deleted.rows_affected() == 1)
}

pub async fn empty_trash(conn: &mut PgConnection, mailbox_id: Uuid) -> Result<u64, sqlx::Error> {
    let deleted =
        sqlx::query("DELETE FROM mail_messages WHERE mailbox_id = $1 AND folder = 'trash'")
            .bind(mailbox_id)
            .execute(&mut *conn)
            .await?;
    Ok(deleted.rows_affected())
}

pub async fn unread_count(conn: &mut PgConnection, mailbox_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM mail_messages \
         WHERE mailbox_id = $1 AND folder = 'inbox' AND read_at IS NULL",
    )
    .bind(mailbox_id)
    .fetch_one(&mut *conn)
    .await
}

/// A message being written: a draft, or about to be sent.
#[derive(Debug, Clone)]
pub struct Draft {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub body: String,
    pub in_reply_to: Option<Uuid>,
}

/// Saves a draft: updates `existing` when it's a draft in this mailbox,
/// otherwise creates one. `None` when `existing` isn't such a draft.
pub async fn save_draft(
    conn: &mut PgConnection,
    mailbox: &Mailbox,
    sent_by: Uuid,
    draft: &Draft,
    existing: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    match existing {
        Some(id) => {
            let updated = sqlx::query(
                "UPDATE mail_messages SET to_addresses = $3, cc_addresses = $4, subject = $5, \
                 body = $6, updated_at = now(), sent_by = $7 \
                 WHERE id = $1 AND mailbox_id = $2 AND folder = 'drafts'",
            )
            .bind(id)
            .bind(mailbox.id)
            .bind(clean_list(&draft.to))
            .bind(clean_list(&draft.cc))
            .bind(&draft.subject)
            .bind(&draft.body)
            .bind(sent_by)
            .execute(&mut *conn)
            .await?;
            Ok((updated.rows_affected() == 1).then_some(id))
        }
        None => {
            let id = new_id();
            insert_own_copy(conn, id, mailbox, sent_by, draft, "drafts").await?;
            Ok(Some(id))
        }
    }
}

async fn insert_own_copy(
    conn: &mut PgConnection,
    id: Uuid,
    mailbox: &Mailbox,
    sent_by: Uuid,
    draft: &Draft,
    folder: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO mail_messages \
         (id, mailbox_id, folder, from_name, from_address, to_addresses, cc_addresses, subject, \
          body, in_reply_to, read_at, sent_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, \
                 (SELECT id FROM mail_messages WHERE id = $10 AND mailbox_id = $2), now(), $11)",
    )
    .bind(id)
    .bind(mailbox.id)
    .bind(folder)
    .bind(&mailbox.display_name)
    .bind(&mailbox.address)
    .bind(clean_list(&draft.to))
    .bind(clean_list(&draft.cc))
    .bind(&draft.subject)
    .bind(&draft.body)
    .bind(draft.in_reply_to)
    .bind(sent_by)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Keeps the sender's copy in `sent`, turning the draft it came from (if
/// any, and still a draft in this mailbox) into it.
pub async fn record_sent(
    conn: &mut PgConnection,
    mailbox: &Mailbox,
    sent_by: Uuid,
    draft: &Draft,
    from_draft: Option<Uuid>,
) -> Result<Uuid, sqlx::Error> {
    if let Some(id) = from_draft {
        let updated = sqlx::query(
            "UPDATE mail_messages SET folder = 'sent', to_addresses = $3, cc_addresses = $4, \
             subject = $5, body = $6, sent_by = $7, created_at = now(), updated_at = now(), \
             read_at = now() WHERE id = $1 AND mailbox_id = $2 AND folder = 'drafts'",
        )
        .bind(id)
        .bind(mailbox.id)
        .bind(clean_list(&draft.to))
        .bind(clean_list(&draft.cc))
        .bind(&draft.subject)
        .bind(&draft.body)
        .bind(sent_by)
        .execute(&mut *conn)
        .await?;
        if updated.rows_affected() == 1 {
            return Ok(id);
        }
    }
    let id = new_id();
    insert_own_copy(conn, id, mailbox, sent_by, draft, "sent").await?;
    Ok(id)
}

/// How many messages a mailbox has sent in the last hour, for send limits.
pub async fn sent_in_last_hour(
    conn: &mut PgConnection,
    mailbox_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM mail_messages WHERE mailbox_id = $1 AND folder = 'sent' \
         AND created_at > now() - interval '1 hour'",
    )
    .bind(mailbox_id)
    .fetch_one(&mut *conn)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_parts_are_safe() {
        assert_eq!(local_part("Ali.Raza"), "ali.raza");
        assert_eq!(local_part("  sara khan "), "sara.khan");
        assert_eq!(local_part("..odd..name.."), "odd.name");
        assert_eq!(local_part("ali_r-2"), "ali_r-2");
        assert_eq!(local_part("عائشہ"), "user");
        assert_eq!(local_part(""), "user");
        assert!(local_part(&"x".repeat(100)).len() <= 48);
    }

    #[test]
    fn recipient_lists_are_lower_cased_deduplicated_and_capped() {
        let list = clean_list(&[
            " A@x.pk ".into(),
            "a@X.pk".into(),
            "".into(),
            "b@x.pk".into(),
        ]);
        assert_eq!(list, vec!["a@x.pk", "b@x.pk"]);
        let many: Vec<String> = (0..80).map(|n| format!("p{n}@x.pk")).collect();
        assert_eq!(clean_list(&many).len(), MAX_RECIPIENTS);
    }

    #[test]
    fn folders() {
        for ok in ["inbox", "sent", "drafts", "trash", "starred"] {
            assert!(valid_folder(ok));
        }
        assert!(!valid_folder("spam"));
    }
}
