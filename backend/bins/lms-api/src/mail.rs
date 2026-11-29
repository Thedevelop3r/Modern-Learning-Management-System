//! LMS mail (docs/plans/0001-signup-admissions-mail.md §3.3): every member's
//! own mailbox at `{local}@{slug}.mail.{platform_domain}`, created the first
//! time they open Mail, and shared mailboxes (`admissions@`) for everyone
//! holding their permission. Read, send, reply, draft, star, trash, restore,
//! delete. Nobody, the owner included, can open another member's personal
//! mailbox through this API.
//!
//! Sending goes through the platform mailer: other LMS addresses and
//! development fake inboxes are delivered by storing a copy; anything else
//! goes out over SMTP (Mailpit locally) from the mailbox's own address. A
//! recipient that can't be reached gets the sender a "Delivery failed"
//! notice in their own inbox, as any mail system would.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_lmsmail::store::{
    self, Draft, MAX_BODY_CHARS, MAX_RECIPIENTS, MAX_SUBJECT_CHARS, Mailbox, Message, MessagePatch,
    MessageSummary,
};
use mlms_mail::LocalMessage;
use mlms_rbac::Resource;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts::normalise_email;
use crate::authz::Access;

/// Messages one mailbox may send per hour.
const SENDS_PER_HOUR: i64 = 100;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(my_mailboxes))
        .routes(routes!(unread_count))
        .routes(routes!(directory))
        .routes(routes!(list_messages, send_message))
        .routes(routes!(read_message, update_message, delete_message))
        .routes(routes!(empty_trash))
}

fn not_found() -> ApiError {
    ApiError::NotFound("No such mailbox".into())
}

fn domain(state: &AppState, access: &Access) -> String {
    state.mail_domain(&access.user.tenant.record.context.slug)
}

/// Whether the signed-in member may use `mailbox`.
fn can_use(access: &Access, mailbox: &Mailbox) -> bool {
    match mailbox.kind.as_str() {
        "personal" => mailbox.user_id == Some(access.user_id()),
        "shared" => mailbox
            .permission
            .as_deref()
            .is_some_and(|permission| access.allows(permission, &Resource::ORGANIZATION)),
        _ => false,
    }
}

async fn usable_mailbox(
    conn: &mut PgConnection,
    access: &Access,
    id: Uuid,
) -> Result<Mailbox, ApiError> {
    let mailbox = store::mailbox(conn, id).await?.ok_or_else(not_found)?;
    if can_use(access, &mailbox) {
        Ok(mailbox)
    } else {
        Err(not_found())
    }
}

/// The mailbox a message is in, when the member may use it.
async fn mailbox_for_message(
    conn: &mut PgConnection,
    access: &Access,
    message_id: Uuid,
) -> Result<Mailbox, ApiError> {
    let missing = || ApiError::NotFound("No such message".into());
    let mailbox_id = store::mailbox_of(conn, message_id)
        .await?
        .ok_or_else(missing)?;
    let mailbox = store::mailbox(conn, mailbox_id)
        .await?
        .ok_or_else(missing)?;
    if can_use(access, &mailbox) {
        Ok(mailbox)
    } else {
        Err(missing())
    }
}

/// Every mailbox the member may use: their own (made now if needed), then
/// shared ones.
async fn usable_mailboxes(
    state: &AppState,
    access: &Access,
    conn: &mut PgConnection,
) -> Result<Vec<Mailbox>, ApiError> {
    let domain = domain(state, access);
    store::ensure_system_mailboxes(conn, &domain, Some(&access.user.tenant.record.name)).await?;
    let mut mailboxes = Vec::new();
    if let Some(own) = store::ensure_personal(conn, access.user_id(), &domain).await? {
        mailboxes.push(own);
    }
    let shared: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM mailboxes WHERE kind = 'shared' ORDER BY address")
            .fetch_all(&mut *conn)
            .await?;
    for id in shared {
        if let Some(mailbox) = store::mailbox(conn, id).await?
            && can_use(access, &mailbox)
        {
            mailboxes.push(mailbox);
        }
    }
    Ok(mailboxes)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MailboxWithUnread {
    #[serde(flatten)]
    pub mailbox: Mailbox,
    pub unread: i64,
}

/// The member's mailboxes: their own first (created the first time), then
/// any shared ones they may use.
#[utoipa::path(
    get,
    path = "/v1/mail/mailboxes",
    tag = "mail",
    security(("bearer" = [])),
    responses((status = 200, description = "Mailboxes", body = [MailboxWithUnread]))
)]
async fn my_mailboxes(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<Vec<MailboxWithUnread>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let mailboxes = usable_mailboxes(&state, &access, &mut conn).await?;
    let mut out = Vec::with_capacity(mailboxes.len());
    for mailbox in mailboxes {
        let unread = store::unread_count(&mut conn, mailbox.id).await?;
        out.push(MailboxWithUnread { mailbox, unread });
    }
    Ok(Json(out))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UnreadCount {
    pub unread: i64,
}

/// Unread messages across every mailbox the member may use, for a badge.
#[utoipa::path(
    get,
    path = "/v1/mail/unread-count",
    tag = "mail",
    security(("bearer" = [])),
    responses((status = 200, description = "Unread", body = UnreadCount))
)]
async fn unread_count(
    State(state): State<AppState>,
    access: Access,
) -> Result<Json<UnreadCount>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let mut unread = 0;
    for mailbox in usable_mailboxes(&state, &access, &mut conn).await? {
        unread += store::unread_count(&mut conn, mailbox.id).await?;
    }
    Ok(Json(UnreadCount { unread }))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DirectoryQuery {
    /// Part of a name or address.
    pub q: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DirectoryEntry {
    pub display_name: String,
    pub address: String,
}

/// The organisation's mail addresses, for "To" suggestions: members who have
/// opened Mail, and shared mailboxes. At most 20.
#[utoipa::path(
    get,
    path = "/v1/mail/directory",
    tag = "mail",
    security(("bearer" = [])),
    params(DirectoryQuery),
    responses((status = 200, description = "Addresses", body = [DirectoryEntry]))
)]
async fn directory(
    access: Access,
    Query(query): Query<DirectoryQuery>,
) -> Result<Json<Vec<DirectoryEntry>>, ApiError> {
    let q = query.q.as_deref().map(str::trim).unwrap_or_default();
    let pattern = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    Ok(Json(
        sqlx::query_as(
            "SELECT display_name, address FROM mailboxes WHERE kind <> 'system' \
             AND (display_name ILIKE $1 OR address ILIKE $1) ORDER BY display_name LIMIT 20",
        )
        .bind(pattern)
        .fetch_all(access.db())
        .await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ListMessagesQuery {
    /// `inbox` (default), `sent`, `drafts`, `trash` or `starred`.
    pub folder: Option<String>,
    pub q: Option<String>,
    #[serde(default)]
    pub unread: bool,
    pub before: Option<Uuid>,
    /// 1–100, default 50.
    pub limit: Option<i64>,
}

/// One folder of a mailbox, newest first.
#[utoipa::path(
    get,
    path = "/v1/mail/mailboxes/{id}/messages",
    tag = "mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Mailbox id"), ListMessagesQuery),
    responses(
        (status = 200, description = "Messages", body = [MessageSummary]),
        (status = 404, description = "Not a mailbox you may use", body = ProblemDetails),
        (status = 422, description = "Unknown folder", body = ProblemDetails)
    )
)]
async fn list_messages(
    access: Access,
    Path(id): Path<Uuid>,
    Query(query): Query<ListMessagesQuery>,
) -> Result<Json<Vec<MessageSummary>>, ApiError> {
    let folder = query.folder.unwrap_or_else(|| "inbox".into());
    if !store::valid_folder(&folder) {
        return Err(ApiError::Unprocessable(format!("Unknown folder: {folder}")));
    }
    let mut conn = access.db().acquire().await?;
    let mailbox = usable_mailbox(&mut conn, &access, id).await?;
    Ok(Json(
        store::list(
            &mut conn,
            mailbox.id,
            &store::ListQuery {
                folder,
                search: query.q,
                unread_only: query.unread,
                before: query.before,
                limit: query.limit.unwrap_or(50),
            },
        )
        .await?,
    ))
}

/// Opens a message, marking it read.
#[utoipa::path(
    get,
    path = "/v1/mail/messages/{id}",
    tag = "mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Message id")),
    responses(
        (status = 200, description = "The message", body = Message),
        (status = 404, description = "Not in a mailbox you may use", body = ProblemDetails)
    )
)]
async fn read_message(access: Access, Path(id): Path<Uuid>) -> Result<Json<Message>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let mailbox = mailbox_for_message(&mut conn, &access, id).await?;
    store::read(&mut conn, mailbox.id, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("No such message".into()))
}

/// Marks read/unread, stars, or moves to or from the trash.
#[utoipa::path(
    patch,
    path = "/v1/mail/messages/{id}",
    tag = "mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Message id")),
    request_body = MessagePatch,
    responses(
        (status = 200, description = "Updated", body = Message),
        (status = 404, description = "Not in a mailbox you may use", body = ProblemDetails),
        (status = 422, description = "Unknown folder", body = ProblemDetails)
    )
)]
async fn update_message(
    access: Access,
    Path(id): Path<Uuid>,
    Json(patch): Json<MessagePatch>,
) -> Result<Json<Message>, ApiError> {
    if let Some(folder) = &patch.folder
        && !matches!(folder.as_str(), "inbox" | "sent" | "drafts" | "trash")
    {
        return Err(ApiError::Unprocessable(format!("Unknown folder: {folder}")));
    }
    let mut conn = access.db().acquire().await?;
    let mailbox = mailbox_for_message(&mut conn, &access, id).await?;
    store::update(&mut conn, mailbox.id, id, &patch)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("No such message".into()))
}

/// Deletes a message (or discards a draft) for good.
#[utoipa::path(
    delete,
    path = "/v1/mail/messages/{id}",
    tag = "mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Message id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "Not in a mailbox you may use", body = ProblemDetails)
    )
)]
async fn delete_message(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut conn = access.db().acquire().await?;
    let mailbox = mailbox_for_message(&mut conn, &access, id).await?;
    if store::delete(&mut conn, mailbox.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound("No such message".into()))
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EmptiedTrash {
    pub deleted: u64,
}

/// Deletes everything in a mailbox's trash for good.
#[utoipa::path(
    delete,
    path = "/v1/mail/mailboxes/{id}/trash",
    tag = "mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Mailbox id")),
    responses(
        (status = 200, description = "Emptied", body = EmptiedTrash),
        (status = 404, description = "Not a mailbox you may use", body = ProblemDetails)
    )
)]
async fn empty_trash(access: Access, Path(id): Path<Uuid>) -> Result<Json<EmptiedTrash>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let mailbox = usable_mailbox(&mut conn, &access, id).await?;
    let deleted = store::empty_trash(&mut conn, mailbox.id).await?;
    Ok(Json(EmptiedTrash { deleted }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ComposeBody {
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    /// The message in this mailbox being replied to.
    pub in_reply_to: Option<Uuid>,
    /// The draft this continues; sending or saving replaces it.
    pub draft_id: Option<Uuid>,
    /// Save (or update) a draft instead of sending.
    #[serde(default)]
    pub save_as_draft: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeliveryResult {
    pub to: String,
    pub delivered: bool,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ComposeResult {
    /// The sent copy, or the saved draft.
    pub id: Uuid,
    pub draft: bool,
    /// Each recipient's outcome; empty for a draft.
    pub deliveries: Vec<DeliveryResult>,
}

fn normalise_recipients(values: &[String], field: &str) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if value.trim().is_empty() {
            continue;
        }
        let address = normalise_email(value).map_err(|_| {
            ApiError::Unprocessable(format!("{field}: {value:?} isn't an email address"))
        })?;
        if !out.contains(&address) {
            out.push(address);
        }
    }
    Ok(out)
}

/// Sends a message from a mailbox, or saves it as a draft.
#[utoipa::path(
    post,
    path = "/v1/mail/mailboxes/{id}/messages",
    tag = "mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Mailbox to send from")),
    request_body = ComposeBody,
    responses(
        (status = 201, description = "Sent or saved", body = ComposeResult),
        (status = 404, description = "Not a mailbox you may use, or no such draft", body = ProblemDetails),
        (status = 422, description = "Invalid recipients, subject or body", body = ProblemDetails),
        (status = 429, description = "Sending too much from this mailbox", body = ProblemDetails)
    )
)]
async fn send_message(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<ComposeBody>,
) -> Result<(StatusCode, Json<ComposeResult>), ApiError> {
    let to = normalise_recipients(&body.to, "to")?;
    let mut cc = normalise_recipients(&body.cc, "cc")?;
    cc.retain(|address| !to.contains(address));
    let subject = body.subject.trim().to_owned();
    if subject.chars().count() > MAX_SUBJECT_CHARS || subject.contains('\n') {
        return Err(ApiError::Unprocessable(format!(
            "The subject must be one line of at most {MAX_SUBJECT_CHARS} characters"
        )));
    }
    if body.body.chars().count() > MAX_BODY_CHARS {
        return Err(ApiError::Unprocessable(format!(
            "The message can be at most {MAX_BODY_CHARS} characters"
        )));
    }
    if to.len() + cc.len() > MAX_RECIPIENTS {
        return Err(ApiError::Unprocessable(format!(
            "At most {MAX_RECIPIENTS} recipients"
        )));
    }

    let mut conn = access.db().acquire().await?;
    let mailbox = usable_mailbox(&mut conn, &access, id).await?;
    let draft = Draft {
        to: to.clone(),
        cc: cc.clone(),
        subject: subject.clone(),
        body: body.body.clone(),
        in_reply_to: body.in_reply_to,
    };

    if body.save_as_draft {
        let saved = store::save_draft(&mut conn, &mailbox, access.user_id(), &draft, body.draft_id)
            .await?
            .ok_or_else(|| ApiError::NotFound("No such draft".into()))?;
        return Ok((
            StatusCode::CREATED,
            Json(ComposeResult {
                id: saved,
                draft: true,
                deliveries: Vec::new(),
            }),
        ));
    }

    if to.is_empty() {
        return Err(ApiError::Unprocessable("Add at least one recipient".into()));
    }
    if store::sent_in_last_hour(&mut conn, mailbox.id).await? >= SENDS_PER_HOUR {
        return Err(ApiError::TooManyRequests {
            detail: format!("This mailbox has sent {SENDS_PER_HOUR} messages in the last hour"),
            retry_after_secs: 600,
        });
    }
    let subject = if subject.is_empty() {
        "(no subject)".to_owned()
    } else {
        subject
    };
    let draft = Draft { subject, ..draft };
    let sent_id =
        store::record_sent(&mut conn, &mailbox, access.user_id(), &draft, body.draft_id).await?;
    drop(conn);

    let from = sender(&mailbox);
    let results = state
        .mailer
        .send_to_many(&to, &cc, &draft.subject, &draft.body, &from)
        .await;
    let deliveries: Vec<DeliveryResult> = results
        .into_iter()
        .map(|r| DeliveryResult {
            delivered: r.result.is_ok(),
            error: r.result.err().map(|err| err.to_string()),
            to: r.address,
        })
        .collect();

    let failed: Vec<&DeliveryResult> = deliveries.iter().filter(|d| !d.delivered).collect();
    if !failed.is_empty() {
        let mut conn = access.db().acquire().await?;
        let domain = domain(&state, &access);
        let lines: Vec<String> = failed
            .iter()
            .map(|d| {
                format!(
                    "  {}: {}",
                    d.to,
                    d.error.as_deref().unwrap_or("unknown error")
                )
            })
            .collect();
        let notice = LocalMessage {
            from_name: Some("Mail Delivery".into()),
            from_address: format!("{}@{domain}", store::NO_REPLY),
            to: mailbox.address.clone(),
            to_addresses: vec![mailbox.address.clone()],
            cc_addresses: Vec::new(),
            subject: format!("Undeliverable: {}", draft.subject)
                .chars()
                .take(MAX_SUBJECT_CHARS)
                .collect(),
            text: format!(
                "Your message \"{}\" couldn't be delivered to:\n\n{}\n\nEveryone else received it.",
                draft.subject,
                lines.join("\n")
            ),
        };
        if let Err(err) = store::deliver(&mut conn, &domain, &notice).await {
            tracing::warn!(error = %err, "storing a delivery-failure notice failed");
        }
    }

    Ok((
        StatusCode::CREATED,
        Json(ComposeResult {
            id: sent_id,
            draft: false,
            deliveries,
        }),
    ))
}

/// `"Display Name" <address>`, the name reduced to characters that can't
/// break the header.
fn sender(mailbox: &Mailbox) -> String {
    let name: String = mailbox
        .display_name
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '<' | '>' | '\r' | '\n'))
        .collect();
    let name = name.trim();
    if name.is_empty() {
        mailbox.address.clone()
    } else {
        format!("\"{name}\" <{}>", mailbox.address)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipients_are_checked_and_deduplicated() {
        let ok = normalise_recipients(
            &[
                " A@x.pk".into(),
                "".into(),
                "a@x.pk".into(),
                "b@y.pk".into(),
            ],
            "to",
        )
        .expect("valid");
        assert_eq!(ok, vec!["a@x.pk", "b@y.pk"]);
        assert!(normalise_recipients(&["nope".into()], "to").is_err());
    }

    #[test]
    fn senders_cannot_break_the_header() {
        let mailbox = Mailbox {
            id: Uuid::now_v7(),
            address: "ali@lgs.mail.modernlms.localhost".into(),
            display_name: "Ali \"x\" <y>\r\n".into(),
            kind: "personal".into(),
            permission: None,
            user_id: None,
        };
        assert_eq!(
            sender(&mailbox),
            "\"Ali x y\" <ali@lgs.mail.modernlms.localhost>"
        );
    }
}
