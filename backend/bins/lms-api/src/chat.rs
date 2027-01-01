//! Direct & group chat (PLAN.md §6): any two signed-in
//! users in the same tenant can message each other, the same "anyone in
//! my organisation" reach announcements already have at the organisation
//! level, just narrowed to one other person -- or, for a group, to a
//! named set of three or more. A conversation is either `kind = 'direct'`
//! (exactly two participants, reused rather than duplicated the next time
//! the same two people start one) or `kind = 'group'` (a name, an owning
//! `created_by` who can manage membership, and no reuse -- the same two
//! people can be in several unrelated groups together). A new message is
//! in-app-and-push notified the same way every other notification in this
//! codebase is, gated by the recipient's own `message` notification preference.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_conversations, start_conversation))
        .routes(routes!(search_messages))
        .routes(routes!(list_messages, send_message))
        .routes(routes!(mark_read))
        .routes(routes!(list_participants, add_participant))
        .routes(routes!(remove_participant))
        .routes(routes!(report_message))
        .routes(routes!(list_message_reports))
        .routes(routes!(resolve_report))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn normalise_body(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ApiError::Unprocessable("Enter a message".into()));
    }
    if value.chars().count() > 4000 {
        return Err(ApiError::Unprocessable(
            "Messages must be at most 4000 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

fn normalise_group_name(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ApiError::Unprocessable("Enter a group name".into()));
    }
    if value.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "Group names must be at most 100 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

/// Whether `user_id` is a participant of `conversation_id`.
async fn is_participant(
    conn: &mut sqlx::PgConnection,
    conversation_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM conversation_participants \
         WHERE conversation_id = $1 AND user_id = $2)",
    )
    .bind(conversation_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Conversation {
    pub id: Uuid,
    /// `direct` or `group`.
    pub kind: String,
    /// The other participant, for a direct conversation only -- `null`
    /// for a group, where there's no single "other" party.
    pub other_user_id: Option<Uuid>,
    /// What to show in a conversation list: the group's own name, or the
    /// other participant's display name for a direct conversation.
    pub display_name: String,
    /// The group's own creator, who alone can manage its membership --
    /// `null` for a direct conversation.
    pub created_by: Option<Uuid>,
    pub last_message_body: Option<String>,
    /// `null` if nothing has been sent yet.
    pub last_message_at: Option<String>,
    pub unread_count: i64,
}

/// `SELECT` for [`Conversation`] followed by the given clause. `$1` is
/// always the caller's own user id. The "other participant" lookup only
/// fires for a direct conversation (`c.kind = 'direct'`) -- a group's
/// display name comes from its own `name` column instead, since there's
/// no single "other" party once there are three or more people.
macro_rules! conversation_select {
    ($rest:literal) => {
        concat!(
            "SELECT c.id, c.kind, other.user_id AS other_user_id, \
             COALESCE(c.name, other.display_name) AS display_name, c.created_by, \
             last_message.body AS last_message_body, \
             to_json(last_message.created_at) #>> '{}' AS last_message_at, \
             (SELECT count(*) FROM messages m \
              WHERE m.conversation_id = c.id AND m.sender_user_id != $1 \
                AND m.created_at > mine.last_read_at) AS unread_count \
             FROM conversations c \
             JOIN conversation_participants mine ON mine.conversation_id = c.id AND mine.user_id = $1 \
             LEFT JOIN LATERAL ( \
                 SELECT cp.user_id, u.display_name FROM conversation_participants cp \
                 JOIN users u ON u.id = cp.user_id \
                 WHERE cp.conversation_id = c.id AND cp.user_id != $1 AND c.kind = 'direct' \
                 LIMIT 1 \
             ) other ON true \
             LEFT JOIN LATERAL ( \
                 SELECT body, created_at FROM messages \
                 WHERE conversation_id = c.id ORDER BY created_at DESC LIMIT 1 \
             ) last_message ON true ",
            $rest
        )
    };
}

/// The signed-in user's direct conversations, most recently active first.
#[utoipa::path(
    get,
    path = "/v1/me/conversations",
    tag = "chat",
    security(("bearer" = [])),
    responses((status = 200, description = "Conversations, most recently active first", body = [Conversation]))
)]
async fn list_conversations(access: Access) -> Result<Json<Vec<Conversation>>, ApiError> {
    Ok(Json(
        sqlx::query_as(conversation_select!(
            "ORDER BY COALESCE(last_message.created_at, c.created_at) DESC"
        ))
        .bind(access.user_id())
        .fetch_all(access.db())
        .await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StartConversationBody {
    /// Set to start (or reuse) a direct conversation. Exactly one of this
    /// or `participant_user_ids` must be set.
    pub recipient_user_id: Option<Uuid>,
    /// Set to create a group: two or more other members. Exactly one of
    /// this or `recipient_user_id` must be set.
    pub participant_user_ids: Option<Vec<Uuid>>,
    /// Required (and only used) when creating a group.
    pub name: Option<String>,
}

/// Starts (or reuses) a direct conversation, or creates a new group.
#[utoipa::path(
    post,
    path = "/v1/me/conversations",
    tag = "chat",
    security(("bearer" = [])),
    request_body = StartConversationBody,
    responses(
        (status = 200, description = "The direct conversation (new or already existing)", body = Conversation),
        (status = 201, description = "The new group", body = Conversation),
        (status = 404, description = "No such recipient or member", body = ProblemDetails),
        (status = 422, description = "Invalid combination of fields, or a bad group name/membership", body = ProblemDetails)
    )
)]
async fn start_conversation(
    access: Access,
    Json(body): Json<StartConversationBody>,
) -> Result<(StatusCode, Json<Conversation>), ApiError> {
    match (body.recipient_user_id, body.participant_user_ids) {
        (Some(recipient_user_id), None) => {
            start_direct_conversation(access, recipient_user_id).await
        }
        (None, Some(participant_user_ids)) => {
            start_group(access, participant_user_ids, body.name).await
        }
        _ => Err(ApiError::Unprocessable(
            "Set exactly one of recipient_user_id or participant_user_ids".into(),
        )),
    }
}

async fn start_direct_conversation(
    access: Access,
    recipient_user_id: Uuid,
) -> Result<(StatusCode, Json<Conversation>), ApiError> {
    if recipient_user_id == access.user_id() {
        return Err(ApiError::Unprocessable(
            "Can't start a conversation with yourself".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let recipient_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND status = 'active')",
    )
    .bind(recipient_user_id)
    .fetch_one(&mut *tx)
    .await?;
    if !recipient_exists {
        return Err(ApiError::NotFound("No such recipient".into()));
    }

    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT mine.conversation_id FROM conversation_participants mine \
         JOIN conversation_participants theirs \
           ON theirs.conversation_id = mine.conversation_id AND theirs.user_id = $2 \
         JOIN conversations c ON c.id = mine.conversation_id \
         WHERE mine.user_id = $1 AND c.kind = 'direct'",
    )
    .bind(access.user_id())
    .bind(recipient_user_id)
    .fetch_optional(&mut *tx)
    .await?;

    let conversation_id = if let Some(id) = existing {
        id
    } else {
        let id = new_id();
        sqlx::query("INSERT INTO conversations (id) VALUES ($1)")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for participant in [access.user_id(), recipient_user_id] {
            sqlx::query(
                "INSERT INTO conversation_participants (conversation_id, user_id) VALUES ($1, $2)",
            )
            .bind(id)
            .bind(participant)
            .execute(&mut *tx)
            .await?;
        }
        id
    };

    let conversation: Conversation = sqlx::query_as(conversation_select!("WHERE c.id = $2"))
        .bind(access.user_id())
        .bind(conversation_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::OK, Json(conversation)))
}

async fn start_group(
    access: Access,
    participant_user_ids: Vec<Uuid>,
    name: Option<String>,
) -> Result<(StatusCode, Json<Conversation>), ApiError> {
    let name = normalise_group_name(name.as_deref().unwrap_or_default())?;
    let mut members: Vec<Uuid> = participant_user_ids
        .into_iter()
        .filter(|id| *id != access.user_id())
        .collect();
    members.sort();
    members.dedup();
    if members.len() < 2 {
        return Err(ApiError::Unprocessable(
            "A group needs at least two other members".into(),
        ));
    }
    if members.len() > 100 {
        return Err(ApiError::Unprocessable(
            "A group can have at most 100 other members".into(),
        ));
    }

    let mut tx = access.db().begin().await?;
    let existing_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE id = ANY($1) AND status = 'active'")
            .bind(&members)
            .fetch_one(&mut *tx)
            .await?;
    if existing_count as usize != members.len() {
        return Err(ApiError::NotFound("No such member".into()));
    }

    let conversation_id = new_id();
    sqlx::query(
        "INSERT INTO conversations (id, kind, name, created_by) VALUES ($1, 'group', $2, $3)",
    )
    .bind(conversation_id)
    .bind(&name)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    for participant in std::iter::once(access.user_id()).chain(members) {
        sqlx::query(
            "INSERT INTO conversation_participants (conversation_id, user_id) VALUES ($1, $2)",
        )
        .bind(conversation_id)
        .bind(participant)
        .execute(&mut *tx)
        .await?;
    }

    let conversation: Conversation = sqlx::query_as(conversation_select!("WHERE c.id = $2"))
        .bind(access.user_id())
        .bind(conversation_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(conversation)))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Message {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub sender_user_id: Uuid,
    pub sender_display_name: String,
    pub body: String,
    pub created_at: String,
}

/// `SELECT` for [`Message`] followed by the given clause.
macro_rules! message_select {
    ($rest:literal) => {
        concat!(
            "SELECT m.id, m.conversation_id, m.sender_user_id, \
             u.display_name AS sender_display_name, m.body, \
             to_json(m.created_at) #>> '{}' AS created_at \
             FROM messages m JOIN users u ON u.id = m.sender_user_id ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, IntoParams)]
struct SearchMessagesQuery {
    /// Search query matched against message bodies.
    q: String,
    /// Optional conversation id to restrict search to a single thread.
    conversation_id: Option<Uuid>,
    /// Maximum results to return (default 50, max 100).
    limit: Option<i64>,
}

/// Full-text search across messages in conversations the caller belongs to.
#[utoipa::path(
    get,
    path = "/v1/me/messages/search",
    tag = "chat",
    security(("bearer" = [])),
    params(SearchMessagesQuery),
    responses(
        (status = 200, description = "Matching messages, newest first", body = [Message])
    )
)]
async fn search_messages(
    access: Access,
    Query(query): Query<SearchMessagesQuery>,
) -> Result<Json<Vec<Message>>, ApiError> {
    let q = query.q.trim();
    if q.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let messages: Vec<Message> = sqlx::query_as(message_select!(
        "JOIN conversation_participants cp \
           ON cp.conversation_id = m.conversation_id AND cp.user_id = $1 \
         WHERE ($2::uuid IS NULL OR m.conversation_id = $2) \
           AND ( \
               to_tsvector('simple', m.body) @@ plainto_tsquery('simple', $3) \
               OR m.body ILIKE '%' || $3 || '%' \
           ) \
         ORDER BY m.created_at DESC \
         LIMIT $4"
    ))
    .bind(access.user_id())
    .bind(query.conversation_id)
    .bind(q)
    .bind(limit)
    .fetch_all(access.db())
    .await?;
    Ok(Json(messages))
}

/// A conversation's messages, oldest first. The caller must be a
/// participant.
#[utoipa::path(
    get,
    path = "/v1/conversations/{id}/messages",
    tag = "chat",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Conversation id")),
    responses(
        (status = 200, description = "Up to 200 most recent messages, oldest first", body = [Message]),
        (status = 403, description = "Not a participant of this conversation", body = ProblemDetails)
    )
)]
async fn list_messages(
    access: Access,
    Path(conversation_id): Path<Uuid>,
) -> Result<Json<Vec<Message>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    if !is_participant(&mut conn, conversation_id, access.user_id()).await? {
        return Err(forbidden());
    }
    let messages: Vec<Message> = sqlx::query_as(message_select!(
        "WHERE m.conversation_id = $1 ORDER BY m.created_at DESC LIMIT 200"
    ))
    .bind(conversation_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(messages.into_iter().rev().collect()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SendMessageBody {
    pub body: String,
}

/// Sends a message in a conversation the caller participates in, and
/// notifies the other participant.
#[utoipa::path(
    post,
    path = "/v1/conversations/{id}/messages",
    tag = "chat",
    security(("bearer" = [])),
    request_body = SendMessageBody,
    params(("id" = Uuid, Path, description = "Conversation id")),
    responses(
        (status = 200, description = "Sent", body = Message),
        (status = 403, description = "Not a participant of this conversation", body = ProblemDetails),
        (status = 422, description = "Empty or too-long message", body = ProblemDetails)
    )
)]
async fn send_message(
    State(state): State<AppState>,
    access: Access,
    Path(conversation_id): Path<Uuid>,
    Json(body): Json<SendMessageBody>,
) -> Result<Json<Message>, ApiError> {
    let text = normalise_body(&body.body)?;
    let mut tx = access.db().begin().await?;
    if !is_participant(&mut tx, conversation_id, access.user_id()).await? {
        return Err(forbidden());
    }
    let message_id = new_id();
    sqlx::query(
        "INSERT INTO messages (id, conversation_id, sender_user_id, body) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(message_id)
    .bind(conversation_id)
    .bind(access.user_id())
    .bind(&text)
    .execute(&mut *tx)
    .await?;
    let message: Message = sqlx::query_as(message_select!("WHERE m.id = $1"))
        .bind(message_id)
        .fetch_one(&mut *tx)
        .await?;

    let recipients: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM conversation_participants \
         WHERE conversation_id = $1 AND user_id != $2",
    )
    .bind(conversation_id)
    .bind(access.user_id())
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    for recipient in recipients {
        mlms_notify::notify(
            access.db(),
            &state.pusher,
            mlms_notify::Notification {
                user_id: recipient,
                kind: mlms_notify::kinds::MESSAGE,
                title: &message.sender_display_name,
                body: &text,
            },
        )
        .await;
    }

    Ok(Json(message))
}

/// Marks a conversation read up to now, for the caller only.
#[utoipa::path(
    put,
    path = "/v1/conversations/{id}/read",
    tag = "chat",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Conversation id")),
    responses(
        (status = 204, description = "Marked read"),
        (status = 403, description = "Not a participant of this conversation", body = ProblemDetails)
    )
)]
async fn mark_read(
    access: Access,
    Path(conversation_id): Path<Uuid>,
) -> Result<axum::http::StatusCode, ApiError> {
    let result = sqlx::query(
        "UPDATE conversation_participants SET last_read_at = now() \
         WHERE conversation_id = $1 AND user_id = $2",
    )
    .bind(conversation_id)
    .bind(access.user_id())
    .execute(access.db())
    .await?;
    if result.rows_affected() == 0 {
        return Err(forbidden());
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Participant {
    pub user_id: Uuid,
    pub display_name: String,
}

/// A conversation's participants. The caller must be a participant.
#[utoipa::path(
    get,
    path = "/v1/conversations/{id}/participants",
    tag = "chat",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Conversation id")),
    responses(
        (status = 200, description = "Participants", body = [Participant]),
        (status = 403, description = "Not a participant of this conversation", body = ProblemDetails)
    )
)]
async fn list_participants(
    access: Access,
    Path(conversation_id): Path<Uuid>,
) -> Result<Json<Vec<Participant>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    if !is_participant(&mut conn, conversation_id, access.user_id()).await? {
        return Err(forbidden());
    }
    Ok(Json(
        sqlx::query_as(
            "SELECT cp.user_id, u.display_name FROM conversation_participants cp \
             JOIN users u ON u.id = cp.user_id \
             WHERE cp.conversation_id = $1 ORDER BY u.display_name",
        )
        .bind(conversation_id)
        .fetch_all(&mut *conn)
        .await?,
    ))
}

/// A conversation's own `kind` and `created_by`, or `None` if it doesn't exist.
async fn conversation_owner(
    conn: &mut sqlx::PgConnection,
    conversation_id: Uuid,
) -> Result<Option<(String, Option<Uuid>)>, ApiError> {
    Ok(
        sqlx::query_as("SELECT kind, created_by FROM conversations WHERE id = $1")
            .bind(conversation_id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddParticipantBody {
    pub user_id: Uuid,
}

/// Adds a member to a group. Only the group's own creator can add
/// members -- direct conversations, being exactly two people by
/// definition, can't take a third.
#[utoipa::path(
    post,
    path = "/v1/conversations/{id}/participants",
    tag = "chat",
    security(("bearer" = [])),
    request_body = AddParticipantBody,
    params(("id" = Uuid, Path, description = "Conversation id")),
    responses(
        (status = 201, description = "Added", body = Participant),
        (status = 403, description = "Not this group's creator", body = ProblemDetails),
        (status = 404, description = "No such conversation or user", body = ProblemDetails),
        (status = 409, description = "Already a member", body = ProblemDetails),
        (status = 422, description = "Not a group", body = ProblemDetails)
    )
)]
async fn add_participant(
    access: Access,
    Path(conversation_id): Path<Uuid>,
    Json(body): Json<AddParticipantBody>,
) -> Result<(StatusCode, Json<Participant>), ApiError> {
    let mut tx = access.db().begin().await?;
    let (kind, created_by) = conversation_owner(&mut tx, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such conversation".into()))?;
    if kind != "group" {
        return Err(ApiError::Unprocessable(
            "Only a group can have members added".into(),
        ));
    }
    if created_by != Some(access.user_id()) {
        return Err(forbidden());
    }
    let user_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND status = 'active')",
    )
    .bind(body.user_id)
    .fetch_one(&mut *tx)
    .await?;
    if !user_exists {
        return Err(ApiError::NotFound("No such user".into()));
    }
    if is_participant(&mut tx, conversation_id, body.user_id).await? {
        return Err(ApiError::Conflict("Already a member".into()));
    }
    sqlx::query("INSERT INTO conversation_participants (conversation_id, user_id) VALUES ($1, $2)")
        .bind(conversation_id)
        .bind(body.user_id)
        .execute(&mut *tx)
        .await?;
    let participant: Participant = sqlx::query_as(
        "SELECT cp.user_id, u.display_name FROM conversation_participants cp \
         JOIN users u ON u.id = cp.user_id \
         WHERE cp.conversation_id = $1 AND cp.user_id = $2",
    )
    .bind(conversation_id)
    .bind(body.user_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(participant)))
}

/// Removes a member from a group: any member can remove themselves
/// (leave); only the group's own creator can remove someone else.
#[utoipa::path(
    delete,
    path = "/v1/conversations/{id}/participants/{user_id}",
    tag = "chat",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Conversation id"),
        ("user_id" = Uuid, Path, description = "Member to remove")
    ),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Not a participant, or not this group's creator", body = ProblemDetails),
        (status = 404, description = "No such conversation, or not a member", body = ProblemDetails),
        (status = 422, description = "Not a group", body = ProblemDetails)
    )
)]
async fn remove_participant(
    access: Access,
    Path((conversation_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let (kind, created_by) = conversation_owner(&mut tx, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such conversation".into()))?;
    if !is_participant(&mut tx, conversation_id, access.user_id()).await? {
        return Err(forbidden());
    }
    if kind != "group" {
        return Err(ApiError::Unprocessable(
            "Only a group can have members removed".into(),
        ));
    }
    if user_id != access.user_id() && created_by != Some(access.user_id()) {
        return Err(forbidden());
    }
    let result = sqlx::query(
        "DELETE FROM conversation_participants WHERE conversation_id = $1 AND user_id = $2",
    )
    .bind(conversation_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("Not a member".into()));
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn normalise_reason(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ApiError::Unprocessable("Enter a reason".into()));
    }
    if value.chars().count() > 500 {
        return Err(ApiError::Unprocessable(
            "Reasons must be at most 500 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MessageReport {
    pub id: Uuid,
    pub conversation_id: Uuid,
    /// `null` once the reported message has been deleted.
    pub message_id: Option<Uuid>,
    pub sender_user_id: Uuid,
    pub sender_display_name: String,
    pub reporter_user_id: Uuid,
    pub reporter_display_name: String,
    /// A snapshot of the message's own body at the moment it was
    /// reported, so a moderator can still review it even after the
    /// message itself is deleted.
    pub message_body: String,
    pub reason: String,
    /// `open` or `resolved`.
    pub status: String,
    /// `null` while still open; `dismissed` or `message_deleted` once resolved.
    pub action_taken: Option<String>,
    pub created_at: String,
}

/// `SELECT` for [`MessageReport`] followed by the given clause.
macro_rules! report_select {
    ($rest:literal) => {
        concat!(
            "SELECT r.id, r.conversation_id, r.message_id, r.sender_user_id, \
             su.display_name AS sender_display_name, r.reporter_user_id, \
             ru.display_name AS reporter_display_name, r.message_body, r.reason, \
             r.status, r.action_taken, to_json(r.created_at) #>> '{}' AS created_at \
             FROM message_reports r \
             JOIN users su ON su.id = r.sender_user_id \
             JOIN users ru ON ru.id = r.reporter_user_id ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReportMessageBody {
    pub reason: String,
}

/// Reports a message for moderation review. The caller must be a
/// participant of the message's own conversation — the same "this is
/// your own conversation" reasoning every other chat endpoint already
/// uses, just for reporting rather than reading or sending.
#[utoipa::path(
    post,
    path = "/v1/messages/{id}/report",
    tag = "chat",
    security(("bearer" = [])),
    request_body = ReportMessageBody,
    params(("id" = Uuid, Path, description = "Message id")),
    responses(
        (status = 201, description = "Reported", body = MessageReport),
        (status = 403, description = "Not a participant of this message's conversation", body = ProblemDetails),
        (status = 404, description = "No such message", body = ProblemDetails),
        (status = 422, description = "Empty or too-long reason", body = ProblemDetails)
    )
)]
async fn report_message(
    access: Access,
    Path(message_id): Path<Uuid>,
    Json(body): Json<ReportMessageBody>,
) -> Result<(StatusCode, Json<MessageReport>), ApiError> {
    let reason = normalise_reason(&body.reason)?;
    let mut tx = access.db().begin().await?;
    let row: Option<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT conversation_id, sender_user_id, body FROM messages WHERE id = $1")
            .bind(message_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (conversation_id, sender_user_id, message_body) =
        row.ok_or_else(|| ApiError::NotFound("No such message".into()))?;
    if !is_participant(&mut tx, conversation_id, access.user_id()).await? {
        return Err(forbidden());
    }
    let report_id = new_id();
    sqlx::query(
        "INSERT INTO message_reports \
         (id, message_id, conversation_id, reporter_user_id, sender_user_id, message_body, reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(report_id)
    .bind(message_id)
    .bind(conversation_id)
    .bind(access.user_id())
    .bind(sender_user_id)
    .bind(&message_body)
    .bind(&reason)
    .execute(&mut *tx)
    .await?;
    let report: MessageReport = sqlx::query_as(report_select!("WHERE r.id = $1"))
        .bind(report_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(report)))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct MessageReportQuery {
    /// `open` or `resolved`; omit for both.
    pub status: Option<String>,
}

/// Reported messages, gated on `chat.moderate` — deliberately an
/// organisation-wide, `admin`-only permission (unlike `leave.manage`'s
/// department scoping): reading someone else's private conversation is a
/// different, more centralised kind of trust.
#[utoipa::path(
    get,
    path = "/v1/message-reports",
    tag = "chat",
    security(("bearer" = [])),
    params(MessageReportQuery),
    responses(
        (status = 200, description = "Reports, newest first", body = [MessageReport]),
        (status = 403, description = "Missing chat.moderate", body = ProblemDetails)
    )
)]
async fn list_message_reports(
    access: Access,
    Query(query): Query<MessageReportQuery>,
) -> Result<Json<Vec<MessageReport>>, ApiError> {
    access.require(keys::CHAT_MODERATE, &Resource::ORGANIZATION)?;
    Ok(Json(
        sqlx::query_as(report_select!(
            "WHERE ($1::text IS NULL OR r.status = $1) ORDER BY r.created_at DESC"
        ))
        .bind(query.status)
        .fetch_all(access.db())
        .await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ResolveReportBody {
    /// `dismiss` or `delete_message`.
    pub action: String,
}

/// Resolves a report: dismisses it, or deletes the reported message
/// outright. Atomic (`WHERE status = 'open'`), the same idempotency-safety
/// shape `grade_change_requests.rs`'s own approve/reject established.
#[utoipa::path(
    post,
    path = "/v1/message-reports/{id}/resolve",
    tag = "chat",
    security(("bearer" = [])),
    request_body = ResolveReportBody,
    params(("id" = Uuid, Path, description = "Report id")),
    responses(
        (status = 200, description = "Resolved", body = MessageReport),
        (status = 403, description = "Missing chat.moderate", body = ProblemDetails),
        (status = 404, description = "No such report", body = ProblemDetails),
        (status = 409, description = "Already resolved", body = ProblemDetails),
        (status = 422, description = "action must be dismiss or delete_message", body = ProblemDetails)
    )
)]
async fn resolve_report(
    access: Access,
    Path(report_id): Path<Uuid>,
    Json(body): Json<ResolveReportBody>,
) -> Result<Json<MessageReport>, ApiError> {
    access.require(keys::CHAT_MODERATE, &Resource::ORGANIZATION)?;
    let action_taken = match body.action.as_str() {
        "dismiss" => "dismissed",
        "delete_message" => "message_deleted",
        _ => {
            return Err(ApiError::Unprocessable(
                "action must be dismiss or delete_message".into(),
            ));
        }
    };
    let mut tx = access.db().begin().await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM message_reports WHERE id = $1)")
            .bind(report_id)
            .fetch_one(&mut *tx)
            .await?;
    if !exists {
        return Err(ApiError::NotFound("No such report".into()));
    }
    let claimed: Option<(Option<Uuid>,)> = sqlx::query_as(
        "UPDATE message_reports SET status = 'resolved', action_taken = $2, \
         resolved_by = $3, resolved_at = now() \
         WHERE id = $1 AND status = 'open' \
         RETURNING message_id",
    )
    .bind(report_id)
    .bind(action_taken)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((message_id,)) = claimed else {
        return Err(ApiError::Conflict(
            "This report has already been resolved".into(),
        ));
    };
    if action_taken == "message_deleted"
        && let Some(message_id) = message_id
    {
        sqlx::query("DELETE FROM messages WHERE id = $1")
            .bind(message_id)
            .execute(&mut *tx)
            .await?;
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "chat.report_resolved",
        "message_report",
        &report_id.to_string(),
        json!({ "action": action_taken }),
    )
    .await?;
    let report: MessageReport = sqlx::query_as(report_select!("WHERE r.id = $1"))
        .bind(report_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(report))
}
