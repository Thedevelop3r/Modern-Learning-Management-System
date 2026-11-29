//! Development fake inboxes (docs/plans/0001-signup-admissions-mail.md §3.2).
//!
//! While the project is under development, someone signing up can ask for a
//! made-up address instead of giving a real one. This platform creates the
//! mailbox (address and password both generated), keeps every message sent
//! to it in the control database, and lets its owner read, reply, trash and
//! delete them on the web app's `/fake-email` page. Nothing addressed to a
//! fake inbox ever leaves the platform: [`FakeMail`] is a
//! [`mlms_mail::LocalDelivery`], so [`mlms_mail::Mailer`] stores mail for
//! `@{fake_mail.domain}` instead of sending it over SMTP.
//!
//! Fake inboxes are platform-wide rather than per organisation, so one can be
//! used to apply to any number of organisations.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use mlms_core::new_id;
use mlms_mail::{LocalDelivery, LocalMessage, MailError, address_domain};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

/// Longest subject a message may have.
pub const MAX_SUBJECT_CHARS: usize = 200;
/// Longest body a message may have.
pub const MAX_BODY_CHARS: usize = 50_000;
/// Most recipients one message may have.
pub const MAX_RECIPIENTS: usize = 50;
/// Characters in a generated password: no look-alikes (`0`/`o`, `1`/`l`/`i`).
const PASSWORD_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
const SUFFIX_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
const ADDRESS_ATTEMPTS: usize = 8;

#[derive(Debug, thiserror::Error)]
pub enum FakeMailError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error("hashing the fake inbox password failed: {0}")]
    Password(String),
    #[error("couldn't find a free fake address for this name")]
    NoFreeAddress,
}

/// What asked for a fake inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatedVia {
    /// An applicant signing up on an organisation's admission portal.
    Portal,
    /// An organisation's first administrator at signup.
    OrgSignup,
    /// Someone on the fake inbox page itself.
    Direct,
}

impl CreatedVia {
    fn as_str(self) -> &'static str {
        match self {
            Self::Portal => "portal",
            Self::OrgSignup => "org_signup",
            Self::Direct => "direct",
        }
    }
}

/// A fake inbox. Its password is never stored or returned, only its hash.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct FakeMailbox {
    pub id: Uuid,
    #[schema(example = "ayesha.malik.k7f2@fakemail.localhost")]
    pub address: String,
    pub display_name: String,
    pub created_at: String,
}

/// A newly created fake inbox with its generated password, shown once.
/// Not `Debug`: it carries the password.
#[derive(Serialize, ToSchema)]
pub struct NewFakeMailbox {
    pub id: Uuid,
    #[schema(example = "ayesha.malik.k7f2@fakemail.localhost")]
    pub address: String,
    pub display_name: String,
    /// Generated; shown only in this response.
    #[schema(example = "k7f2-x9qa-m4tr")]
    pub password: String,
}

/// A mailbox folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Folder {
    Inbox,
    Sent,
    Trash,
}

impl Folder {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Sent => "sent",
            Self::Trash => "trash",
        }
    }
}

/// One message in a listing: everything but the full body.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct MessageSummary {
    pub id: Uuid,
    pub folder: String,
    pub from_name: Option<String>,
    pub from_address: String,
    pub to_addresses: Vec<String>,
    pub subject: String,
    /// The start of the body, on one line.
    pub snippet: String,
    pub read: bool,
    pub created_at: String,
}

/// A whole message.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Message {
    pub id: Uuid,
    pub folder: String,
    pub from_name: Option<String>,
    pub from_address: String,
    pub to_addresses: Vec<String>,
    pub subject: String,
    pub body: String,
    pub in_reply_to: Option<Uuid>,
    pub read: bool,
    pub created_at: String,
}

/// Which messages to list.
#[derive(Debug, Clone)]
pub struct ListQuery {
    pub folder: Folder,
    /// Case-insensitive match on subject, body, sender or recipients.
    pub search: Option<String>,
    pub unread_only: bool,
    /// Only messages older than this one (keyset paging).
    pub before: Option<Uuid>,
    pub limit: i64,
}

/// A change to one message.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct MessagePatch {
    /// Mark read (`true`) or unread (`false`).
    pub read: Option<bool>,
    /// `trash` moves it to the trash; `inbox` or `sent` restores it from the
    /// trash to wherever it came from (the value only says "not trash").
    pub folder: Option<Folder>,
}

const SUMMARY_COLUMNS: &str = "id, folder, from_name, from_address, to_addresses, subject, \
    left(regexp_replace(body, '\\s+', ' ', 'g'), 140) AS snippet, read_at IS NOT NULL AS read, \
    to_json(created_at) #>> '{}' AS created_at";
const MESSAGE_COLUMNS: &str = "id, folder, from_name, from_address, to_addresses, subject, body, \
    in_reply_to, read_at IS NOT NULL AS read, to_json(created_at) #>> '{}' AS created_at";

/// Fake inboxes in the control database. Cheap to clone.
#[derive(Clone)]
pub struct FakeMail {
    pool: PgPool,
    domain: Arc<str>,
}

impl FakeMail {
    /// `domain` is `fake_mail.domain`, e.g. `fakemail.localhost`.
    pub fn new(pool: PgPool, domain: &str) -> Self {
        Self {
            pool,
            domain: domain.trim().to_ascii_lowercase().into(),
        }
    }

    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// `mailer`, delivering mail for fake addresses into these inboxes
    /// instead of over its own transport.
    #[must_use]
    pub fn route_through(&self, mailer: mlms_mail::Mailer) -> mlms_mail::Mailer {
        mailer.with_local_delivery(Arc::new(self.clone()))
    }

    /// Whether `address` is a fake one, by its domain alone.
    pub fn is_fake_address(&self, address: &str) -> bool {
        address_domain(address).as_deref() == Some(&*self.domain)
    }

    /// Creates a fake inbox with a generated address and password, on
    /// `conn` so a caller can make it part of its own transaction (a signup
    /// that fails then leaves no inbox behind).
    pub async fn create_mailbox(
        &self,
        conn: &mut PgConnection,
        display_name: &str,
        via: CreatedVia,
    ) -> Result<NewFakeMailbox, FakeMailError> {
        let display_name = display_name.trim();
        let display_name = if display_name.is_empty() {
            "Fake inbox".to_owned()
        } else {
            display_name.chars().take(200).collect()
        };
        let password = generate_password();
        let to_hash = password.clone();
        let password_hash = tokio::task::spawn_blocking(move || mlms_auth::hash_password(&to_hash))
            .await
            .map_err(|err| FakeMailError::Password(err.to_string()))?
            .map_err(|err| FakeMailError::Password(err.to_string()))?;
        let stem = address_stem(&display_name);

        for _ in 0..ADDRESS_ATTEMPTS {
            let address = format!("{stem}.{}@{}", random_suffix(), self.domain);
            let id = new_id();
            let inserted = sqlx::query(
                "INSERT INTO fake_mailboxes (id, address, display_name, password_hash, created_via) \
                 VALUES ($1, $2, $3, $4, $5) ON CONFLICT (address) DO NOTHING",
            )
            .bind(id)
            .bind(&address)
            .bind(&display_name)
            .bind(&password_hash)
            .bind(via.as_str())
            .execute(&mut *conn)
            .await?;
            if inserted.rows_affected() == 1 {
                tracing::info!(%id, via = via.as_str(), "fake inbox created");
                return Ok(NewFakeMailbox {
                    id,
                    address,
                    display_name,
                    password,
                });
            }
        }
        Err(FakeMailError::NoFreeAddress)
    }

    /// The fake inbox at `address` if `password` is right. Takes the same
    /// time whether or not the address exists.
    pub async fn authenticate(
        &self,
        address: &str,
        password: &str,
    ) -> Result<Option<FakeMailbox>, FakeMailError> {
        let address = address.trim().to_ascii_lowercase();
        let row: Option<(Uuid, String)> =
            sqlx::query_as("SELECT id, password_hash FROM fake_mailboxes WHERE address = $1")
                .bind(&address)
                .fetch_optional(&self.pool)
                .await?;
        let (id, hash) = row.unzip();
        let password = password.to_owned();
        let matches = tokio::task::spawn_blocking(move || {
            mlms_auth::verify_password_or_dummy(&password, hash.as_deref())
        })
        .await
        .map_err(|err| FakeMailError::Password(err.to_string()))?;
        let Some(id) = id.filter(|_| matches) else {
            return Ok(None);
        };
        sqlx::query("UPDATE fake_mailboxes SET last_sign_in_at = now() WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(self.mailbox(id).await?)
    }

    pub async fn mailbox(&self, id: Uuid) -> Result<Option<FakeMailbox>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, address, display_name, to_json(created_at) #>> '{}' AS created_at \
             FROM fake_mailboxes WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn unread_count(&self, mailbox_id: Uuid) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT count(*) FROM fake_mail_messages \
             WHERE mailbox_id = $1 AND folder = 'inbox' AND read_at IS NULL",
        )
        .bind(mailbox_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Newest first.
    pub async fn list(
        &self,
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
            "SELECT {SUMMARY_COLUMNS} FROM fake_mail_messages \
             WHERE mailbox_id = $1 AND folder = $2 \
               AND ($3::text IS NULL OR subject ILIKE $3 OR body ILIKE $3 \
                    OR from_address ILIKE $3 OR coalesce(from_name, '') ILIKE $3 \
                    OR array_to_string(to_addresses, ' ') ILIKE $3) \
               AND (NOT $4 OR read_at IS NULL) \
               AND ($5::uuid IS NULL OR (created_at, id) < ( \
                    SELECT created_at, id FROM fake_mail_messages WHERE id = $5 AND mailbox_id = $1)) \
             ORDER BY created_at DESC, id DESC LIMIT $6"
        )))
        .bind(mailbox_id)
        .bind(query.folder.as_str())
        .bind(search)
        .bind(query.unread_only)
        .bind(query.before)
        .bind(query.limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await
    }

    /// One message; reading an unread one marks it read.
    pub async fn read(&self, mailbox_id: Uuid, id: Uuid) -> Result<Option<Message>, sqlx::Error> {
        sqlx::query(
            "UPDATE fake_mail_messages SET read_at = now() \
             WHERE id = $1 AND mailbox_id = $2 AND read_at IS NULL",
        )
        .bind(id)
        .bind(mailbox_id)
        .execute(&self.pool)
        .await?;
        self.message(mailbox_id, id).await
    }

    async fn message(&self, mailbox_id: Uuid, id: Uuid) -> Result<Option<Message>, sqlx::Error> {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {MESSAGE_COLUMNS} FROM fake_mail_messages WHERE id = $1 AND mailbox_id = $2"
        )))
        .bind(id)
        .bind(mailbox_id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Marks read/unread and moves to or from the trash. `None` when the
    /// message isn't in this mailbox.
    pub async fn update(
        &self,
        mailbox_id: Uuid,
        id: Uuid,
        patch: &MessagePatch,
    ) -> Result<Option<Message>, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let exists: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM fake_mail_messages WHERE id = $1 AND mailbox_id = $2 FOR UPDATE",
        )
        .bind(id)
        .bind(mailbox_id)
        .fetch_optional(&mut *tx)
        .await?;
        if exists.is_none() {
            return Ok(None);
        }
        if let Some(read) = patch.read {
            sqlx::query(
                "UPDATE fake_mail_messages \
                 SET read_at = CASE WHEN $2 THEN coalesce(read_at, now()) ELSE NULL END \
                 WHERE id = $1",
            )
            .bind(id)
            .bind(read)
            .execute(&mut *tx)
            .await?;
        }
        match patch.folder {
            Some(Folder::Trash) => {
                sqlx::query(
                    "UPDATE fake_mail_messages SET previous_folder = folder, folder = 'trash' \
                     WHERE id = $1 AND folder <> 'trash'",
                )
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            Some(Folder::Inbox | Folder::Sent) => {
                sqlx::query(
                    "UPDATE fake_mail_messages SET folder = previous_folder, previous_folder = NULL \
                     WHERE id = $1 AND folder = 'trash'",
                )
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            None => {}
        }
        tx.commit().await?;
        self.message(mailbox_id, id).await
    }

    /// Deletes one message for good. `false` when it isn't in this mailbox.
    pub async fn delete(&self, mailbox_id: Uuid, id: Uuid) -> Result<bool, sqlx::Error> {
        let deleted =
            sqlx::query("DELETE FROM fake_mail_messages WHERE id = $1 AND mailbox_id = $2")
                .bind(id)
                .bind(mailbox_id)
                .execute(&self.pool)
                .await?;
        Ok(deleted.rows_affected() == 1)
    }

    /// Deletes everything in the trash; returns how many.
    pub async fn empty_trash(&self, mailbox_id: Uuid) -> Result<u64, sqlx::Error> {
        let deleted = sqlx::query(
            "DELETE FROM fake_mail_messages WHERE mailbox_id = $1 AND folder = 'trash'",
        )
        .bind(mailbox_id)
        .execute(&self.pool)
        .await?;
        Ok(deleted.rows_affected())
    }

    /// Keeps the sender's own copy of a message it's about to send, in its
    /// `sent` folder. Delivery to each recipient is separate (through the
    /// [`mlms_mail::Mailer`]), so a recipient that bounces still leaves the
    /// sent copy in place, the way any mail client behaves.
    /// `in_reply_to` is kept only when it's a message in this same mailbox.
    pub async fn record_sent(
        &self,
        mailbox: &FakeMailbox,
        to: &[String],
        subject: &str,
        body: &str,
        in_reply_to: Option<Uuid>,
    ) -> Result<Uuid, sqlx::Error> {
        let id = new_id();
        sqlx::query(
            "INSERT INTO fake_mail_messages \
             (id, mailbox_id, folder, from_name, from_address, to_addresses, subject, body, \
              in_reply_to, read_at) \
             VALUES ($1, $2, 'sent', $3, $4, $5, $6, $7, \
                     (SELECT id FROM fake_mail_messages WHERE id = $8 AND mailbox_id = $2), now())",
        )
        .bind(id)
        .bind(mailbox.id)
        .bind(&mailbox.display_name)
        .bind(&mailbox.address)
        .bind(to)
        .bind(subject)
        .bind(body)
        .bind(in_reply_to)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    async fn store_incoming(&self, message: LocalMessage) -> Result<(), MailError> {
        let to = message.to.trim().to_ascii_lowercase();
        let mailbox_id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM fake_mailboxes WHERE address = $1")
                .bind(&to)
                .fetch_optional(&self.pool)
                .await
                .map_err(MailError::delivery)?;
        let Some(mailbox_id) = mailbox_id else {
            return Err(MailError::delivery(format!("no fake inbox at {to}")));
        };
        let subject: String = message.subject.chars().take(MAX_SUBJECT_CHARS).collect();
        let body: String = message.text.chars().take(MAX_BODY_CHARS).collect();
        // Everyone it was addressed to and copied to (no separate Cc here).
        let mut recipients: Vec<String> = message
            .to_addresses
            .iter()
            .chain(&message.cc_addresses)
            .map(|a| a.trim().to_ascii_lowercase())
            .collect();
        recipients.dedup();
        recipients.truncate(MAX_RECIPIENTS);
        if recipients.is_empty() {
            recipients.push(to.clone());
        }
        sqlx::query(
            "INSERT INTO fake_mail_messages \
             (id, mailbox_id, folder, from_name, from_address, to_addresses, subject, body) \
             VALUES ($1, $2, 'inbox', $3, $4, $5, $6, $7)",
        )
        .bind(new_id())
        .bind(mailbox_id)
        .bind(message.from_name.as_deref())
        .bind(message.from_address.to_ascii_lowercase())
        .bind(recipients)
        .bind(subject)
        .bind(body)
        .execute(&self.pool)
        .await
        .map_err(MailError::delivery)?;
        Ok(())
    }
}

impl LocalDelivery for FakeMail {
    fn claims(&self, address: &str) -> bool {
        self.is_fake_address(address)
    }

    fn deliver<'a>(
        &'a self,
        message: LocalMessage,
    ) -> Pin<Box<dyn Future<Output = Result<(), MailError>> + Send + 'a>> {
        Box::pin(self.store_incoming(message))
    }
}

/// `abcd-efgh-jkmn`: 12 random characters from a 31-letter alphabet (about
/// 59 bits), meets every password rule on the platform (12+ characters).
pub fn generate_password() -> String {
    let chars: Vec<char> = (0..12)
        .map(|_| char::from(PASSWORD_ALPHABET[rand::random_range(0..PASSWORD_ALPHABET.len())]))
        .collect();
    chars
        .chunks(4)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

fn random_suffix() -> String {
    (0..4)
        .map(|_| char::from(SUFFIX_ALPHABET[rand::random_range(0..SUFFIX_ALPHABET.len())]))
        .collect()
}

/// The readable part of a fake address: the name's ASCII letters and digits,
/// lower case, words joined by dots, at most 40 characters; `inbox` when
/// nothing usable is left.
pub fn address_stem(display_name: &str) -> String {
    let words: Vec<String> = display_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut stem = String::new();
    for word in words {
        let extra = if stem.is_empty() {
            word.len()
        } else {
            word.len() + 1
        };
        if stem.len() + extra > 40 {
            break;
        }
        if !stem.is_empty() {
            stem.push('.');
        }
        stem.push_str(&word);
    }
    if stem.is_empty() {
        "inbox".to_owned()
    } else {
        stem
    }
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_come_from_the_name() {
        assert_eq!(address_stem("Ayesha Malik"), "ayesha.malik");
        assert_eq!(address_stem("  Sara  O'Neil-Khan "), "sara.o.neil.khan");
        assert_eq!(address_stem("عائشہ"), "inbox");
        assert_eq!(address_stem(""), "inbox");
        let long = address_stem(&"word ".repeat(30));
        assert!(long.len() <= 40, "{long}");
        assert!(!long.ends_with('.'));
    }

    #[test]
    fn passwords_are_long_enough_and_unambiguous() {
        for _ in 0..50 {
            let password = generate_password();
            assert_eq!(password.len(), 14, "{password}");
            assert_eq!(password.matches('-').count(), 2);
            assert!(
                password
                    .bytes()
                    .all(|b| b == b'-' || PASSWORD_ALPHABET.contains(&b)),
                "{password}"
            );
        }
        assert_ne!(generate_password(), generate_password());
    }

    #[test]
    fn like_patterns_are_escaped() {
        assert_eq!(escape_like("50%_off\\"), "50\\%\\_off\\\\");
    }

    #[tokio::test]
    async fn only_the_fake_domain_is_claimed() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://nobody@127.0.0.1:1/none")
            .expect("lazy pool");
        let fake = FakeMail::new(pool, " FakeMail.Localhost ");
        assert!(fake.claims("ayesha.k7f2@fakemail.localhost"));
        assert!(fake.claims("Ayesha.K7F2@FAKEMAIL.localhost"));
        assert!(!fake.claims("ayesha@fakemail.localhost.evil.test"));
        assert!(!fake.claims("ayesha@hps.mail.modernlms.localhost"));
        assert!(!fake.claims("not-an-address"));
    }
}
