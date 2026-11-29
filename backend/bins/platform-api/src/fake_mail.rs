//! Development fake inboxes over HTTP (docs/plans/0001-signup-admissions-mail.md
//! §3.2): create one, sign in to it, and read, reply to, trash and delete its
//! mail. The web app's `/fake-email-signin` and `/fake-email` pages use these
//! through its own server routes. Every route answers 404 when fake mail
//! isn't active (`Settings::fake_mail_active`), so nothing here exists in a
//! deployment that doesn't use it.
//!
//! Sessions are short-lived signed tokens with no refresh: a fake inbox holds
//! nothing worth a long session, and signing in again is one form.

use axum::Json;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use mlms_fakemail::{
    CreatedVia, FakeMail, FakeMailbox, Folder, ListQuery, MAX_BODY_CHARS, MAX_RECIPIENTS,
    MAX_SUBJECT_CHARS, Message, MessagePatch, MessageSummary, NewFakeMailbox,
};
use mlms_http_common::rate_limit::ClientIp;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::signup::is_plausible_email;

const DISABLED: &str = "Fake email isn't available on this deployment";

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(status))
        .routes(routes!(create_mailbox))
        .routes(routes!(login))
        .routes(routes!(me))
        .routes(routes!(list_messages, send_message))
        .routes(routes!(read_message, update_message, delete_message))
        .routes(routes!(empty_trash))
}

fn fake_mail(state: &AppState) -> Result<&FakeMail, ApiError> {
    state
        .fake_mail
        .as_ref()
        .ok_or_else(|| ApiError::NotFound(DISABLED.into()))
}

/// The fake inbox a request is signed in to.
pub struct FakeMailSession {
    pub mailbox: FakeMailbox,
}

impl FromRequestParts<AppState> for FakeMailSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let fake = fake_mail(state)?;
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;
        let claims = state
            .fake_mail_tokens
            .verify(token)
            .map_err(|_| ApiError::Unauthorized)?;
        let mailbox = fake
            .mailbox(claims.sub)
            .await?
            .ok_or(ApiError::Unauthorized)?;
        Ok(Self { mailbox })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FakeMailStatus {
    /// Whether fake inboxes can be created and used here.
    pub enabled: bool,
    /// Domain of every fake address, when enabled.
    #[schema(example = "fakemail.localhost")]
    pub domain: Option<String>,
}

/// Whether fake email is available, so signup pages know whether to offer it.
/// The one fake-mail route that answers even when it's off.
#[utoipa::path(
    get,
    path = "/v1/fake-mail/status",
    tag = "fake-mail",
    responses((status = 200, description = "Availability", body = FakeMailStatus))
)]
async fn status(State(state): State<AppState>) -> Json<FakeMailStatus> {
    Json(FakeMailStatus {
        enabled: state.fake_mail.is_some(),
        domain: state
            .fake_mail
            .as_ref()
            .map(|fake| fake.domain().to_owned()),
    })
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateMailboxRequest {
    /// Whose inbox it is; the address is made from it.
    #[schema(example = "Ayesha Malik")]
    pub display_name: String,
}

/// Creates a fake inbox with a generated address and password. The password
/// is shown only in this response.
#[utoipa::path(
    post,
    path = "/v1/fake-mail/mailboxes",
    tag = "fake-mail",
    request_body = CreateMailboxRequest,
    responses(
        (status = 201, description = "Created", body = NewFakeMailbox),
        (status = 404, description = "Fake email isn't available", body = ProblemDetails),
        (status = 422, description = "No name given", body = ProblemDetails),
        (status = 429, description = "Too many fake inboxes from this network", body = ProblemDetails)
    )
)]
async fn create_mailbox(
    State(state): State<AppState>,
    client_ip: ClientIp,
    Json(request): Json<CreateMailboxRequest>,
) -> Result<(StatusCode, Json<NewFakeMailbox>), ApiError> {
    let fake = fake_mail(&state)?;
    let name = request.display_name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "display_name must be 1–200 characters".into(),
        ));
    }
    state.fake_mail_limiter.check(client_ip).await?;
    let mut conn = state.pool.acquire().await?;
    let created = fake
        .create_mailbox(&mut conn, name, CreatedVia::Direct)
        .await
        .map_err(anyhow::Error::from)?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[derive(Deserialize, ToSchema)]
pub struct FakeMailLoginRequest {
    #[schema(example = "ayesha.malik.k7f2@fakemail.localhost")]
    pub address: String,
    #[schema(format = Password)]
    pub password: String,
}

/// Not `Debug`: carries a token.
#[derive(Serialize, ToSchema)]
pub struct FakeMailSessionResponse {
    pub access_token: String,
    pub token_type: &'static str,
    /// Seconds until the token expires; sign in again after that.
    pub expires_in: u64,
    pub mailbox: FakeMailbox,
}

/// Signs in to a fake inbox.
#[utoipa::path(
    post,
    path = "/v1/fake-mail/auth/login",
    tag = "fake-mail",
    request_body = FakeMailLoginRequest,
    responses(
        (status = 200, description = "Signed in", body = FakeMailSessionResponse),
        (status = 401, description = "Wrong address or password", body = ProblemDetails),
        (status = 404, description = "Fake email isn't available", body = ProblemDetails),
        (status = 429, description = "Too many attempts from this network", body = ProblemDetails)
    )
)]
async fn login(
    State(state): State<AppState>,
    client_ip: ClientIp,
    Json(request): Json<FakeMailLoginRequest>,
) -> Result<Json<FakeMailSessionResponse>, ApiError> {
    let fake = fake_mail(&state)?;
    state.platform_login_limiter.check(client_ip).await?;
    let mailbox = fake
        .authenticate(&request.address, &request.password)
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(ApiError::Unauthorized)?;
    let (access_token, claims) = state
        .fake_mail_tokens
        .issue(mailbox.id, Uuid::now_v7())
        .map_err(anyhow::Error::from)?;
    Ok(Json(FakeMailSessionResponse {
        access_token,
        token_type: "Bearer",
        expires_in: claims.exp.saturating_sub(claims.iat),
        mailbox,
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FakeMailMe {
    #[serde(flatten)]
    pub mailbox: FakeMailbox,
    pub unread: i64,
}

/// The signed-in fake inbox and its unread count.
#[utoipa::path(
    get,
    path = "/v1/fake-mail/me",
    tag = "fake-mail",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The inbox", body = FakeMailMe),
        (status = 401, description = "Not signed in", body = ProblemDetails)
    )
)]
async fn me(
    State(state): State<AppState>,
    session: FakeMailSession,
) -> Result<Json<FakeMailMe>, ApiError> {
    let unread = fake_mail(&state)?.unread_count(session.mailbox.id).await?;
    Ok(Json(FakeMailMe {
        mailbox: session.mailbox,
        unread,
    }))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ListMessagesQuery {
    /// `inbox` (default), `sent` or `trash`.
    pub folder: Option<Folder>,
    /// Matches subject, body, sender or recipients.
    pub q: Option<String>,
    /// Only unread messages.
    #[serde(default)]
    pub unread: bool,
    /// Only messages older than this one, for the next page.
    pub before: Option<Uuid>,
    /// 1–100, default 50.
    pub limit: Option<i64>,
}

/// Lists a folder, newest first.
#[utoipa::path(
    get,
    path = "/v1/fake-mail/messages",
    tag = "fake-mail",
    security(("bearer" = [])),
    params(ListMessagesQuery),
    responses(
        (status = 200, description = "Messages", body = [MessageSummary]),
        (status = 401, description = "Not signed in", body = ProblemDetails)
    )
)]
async fn list_messages(
    State(state): State<AppState>,
    session: FakeMailSession,
    Query(query): Query<ListMessagesQuery>,
) -> Result<Json<Vec<MessageSummary>>, ApiError> {
    let messages = fake_mail(&state)?
        .list(
            session.mailbox.id,
            &ListQuery {
                folder: query.folder.unwrap_or(Folder::Inbox),
                search: query.q,
                unread_only: query.unread,
                before: query.before,
                limit: query.limit.unwrap_or(50),
            },
        )
        .await?;
    Ok(Json(messages))
}

/// Opens a message, marking it read.
#[utoipa::path(
    get,
    path = "/v1/fake-mail/messages/{id}",
    tag = "fake-mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Message id")),
    responses(
        (status = 200, description = "The message", body = Message),
        (status = 404, description = "Not in this inbox", body = ProblemDetails)
    )
)]
async fn read_message(
    State(state): State<AppState>,
    session: FakeMailSession,
    Path(id): Path<Uuid>,
) -> Result<Json<Message>, ApiError> {
    fake_mail(&state)?
        .read(session.mailbox.id, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("No such message".into()))
}

/// Marks a message read or unread, or moves it to or from the trash.
#[utoipa::path(
    patch,
    path = "/v1/fake-mail/messages/{id}",
    tag = "fake-mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Message id")),
    request_body = MessagePatch,
    responses(
        (status = 200, description = "Updated", body = Message),
        (status = 404, description = "Not in this inbox", body = ProblemDetails)
    )
)]
async fn update_message(
    State(state): State<AppState>,
    session: FakeMailSession,
    Path(id): Path<Uuid>,
    Json(patch): Json<MessagePatch>,
) -> Result<Json<Message>, ApiError> {
    fake_mail(&state)?
        .update(session.mailbox.id, id, &patch)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("No such message".into()))
}

/// Deletes a message for good.
#[utoipa::path(
    delete,
    path = "/v1/fake-mail/messages/{id}",
    tag = "fake-mail",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Message id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "Not in this inbox", body = ProblemDetails)
    )
)]
async fn delete_message(
    State(state): State<AppState>,
    session: FakeMailSession,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    if fake_mail(&state)?.delete(session.mailbox.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound("No such message".into()))
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EmptiedTrash {
    pub deleted: u64,
}

/// Deletes everything in the trash for good.
#[utoipa::path(
    delete,
    path = "/v1/fake-mail/trash",
    tag = "fake-mail",
    security(("bearer" = [])),
    responses((status = 200, description = "Emptied", body = EmptiedTrash))
)]
async fn empty_trash(
    State(state): State<AppState>,
    session: FakeMailSession,
) -> Result<Json<EmptiedTrash>, ApiError> {
    let deleted = fake_mail(&state)?.empty_trash(session.mailbox.id).await?;
    Ok(Json(EmptiedTrash { deleted }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SendMessageRequest {
    /// 1–50 addresses: other fake inboxes, organisations' LMS addresses, or
    /// anywhere else (which locally reaches Mailpit).
    pub to: Vec<String>,
    pub subject: String,
    pub body: String,
    /// The message in this inbox being replied to, if any.
    pub in_reply_to: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeliveryResult {
    pub to: String,
    pub delivered: bool,
    /// Why it wasn't, when it wasn't.
    pub error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SentMessage {
    /// The sent copy, in this inbox's `sent` folder.
    pub id: Uuid,
    pub deliveries: Vec<DeliveryResult>,
}

/// Sends (or replies to) a message. The sent copy is kept even when some
/// recipients can't be reached; each one's outcome is in `deliveries`.
#[utoipa::path(
    post,
    path = "/v1/fake-mail/messages",
    tag = "fake-mail",
    security(("bearer" = [])),
    request_body = SendMessageRequest,
    responses(
        (status = 201, description = "Sent", body = SentMessage),
        (status = 422, description = "Invalid recipients, subject or body", body = ProblemDetails)
    )
)]
async fn send_message(
    State(state): State<AppState>,
    session: FakeMailSession,
    Json(request): Json<SendMessageRequest>,
) -> Result<(StatusCode, Json<SentMessage>), ApiError> {
    let fake = fake_mail(&state)?;
    let mut to: Vec<String> = Vec::new();
    for address in &request.to {
        let address = address.trim().to_ascii_lowercase();
        if !is_plausible_email(&address) {
            return Err(ApiError::Unprocessable(format!(
                "{address:?} isn't an email address"
            )));
        }
        if !to.contains(&address) {
            to.push(address);
        }
    }
    if to.is_empty() || to.len() > MAX_RECIPIENTS {
        return Err(ApiError::Unprocessable(format!(
            "Send to 1–{MAX_RECIPIENTS} addresses"
        )));
    }
    let subject = request.subject.trim();
    if subject.chars().count() > MAX_SUBJECT_CHARS {
        return Err(ApiError::Unprocessable(format!(
            "The subject can be at most {MAX_SUBJECT_CHARS} characters"
        )));
    }
    let subject = if subject.is_empty() {
        "(no subject)"
    } else {
        subject
    };
    if request.body.chars().count() > MAX_BODY_CHARS {
        return Err(ApiError::Unprocessable(format!(
            "The message can be at most {MAX_BODY_CHARS} characters"
        )));
    }

    let mailbox = &session.mailbox;
    let id = fake
        .record_sent(mailbox, &to, subject, &request.body, request.in_reply_to)
        .await?;
    let from = sender(mailbox);
    let deliveries = state
        .mailer
        .send_to_many(&to, &[], subject, &request.body, &from)
        .await
        .into_iter()
        .map(|r| DeliveryResult {
            delivered: r.result.is_ok(),
            error: r.result.err().map(|err| err.to_string()),
            to: r.address,
        })
        .collect();
    Ok((StatusCode::CREATED, Json(SentMessage { id, deliveries })))
}

/// `"Display Name" <address>`, with the name reduced to characters that
/// can't break the header.
fn sender(mailbox: &FakeMailbox) -> String {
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

    fn mailbox(display_name: &str) -> FakeMailbox {
        FakeMailbox {
            id: Uuid::now_v7(),
            address: "a.b.k7f2@fakemail.localhost".into(),
            display_name: display_name.into(),
            created_at: String::new(),
        }
    }

    #[test]
    fn sender_names_cannot_break_the_header() {
        assert_eq!(
            sender(&mailbox("Ayesha Malik")),
            "\"Ayesha Malik\" <a.b.k7f2@fakemail.localhost>"
        );
        assert_eq!(
            sender(&mailbox("Eve \"x\" <evil@test>\r\nBcc: y")),
            "\"Eve x evil@testBcc: y\" <a.b.k7f2@fakemail.localhost>"
        );
        assert_eq!(sender(&mailbox(" \" ")), "a.b.k7f2@fakemail.localhost");
    }
}
