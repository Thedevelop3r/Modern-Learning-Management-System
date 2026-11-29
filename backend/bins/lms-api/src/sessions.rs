//! Signed-in sessions with rotating refresh tokens (PLAN.md §8).
//!
//! Each sign-in starts a session. Access tokens carry the session id and are
//! refused once it is revoked, so signing out, remote sign-out, password
//! changes and suspension take effect on the next request. Refresh tokens are
//! stored hashed and replaced on every use; presenting a replaced one means it
//! was copied, so the whole session is revoked.
//!
//! Two refreshes racing with the same token look like reuse and sign the
//! device out; clients must refresh one request at a time.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_auth::RefreshToken;
use mlms_core::new_id;
use mlms_http_common::rate_limit::ClientIp;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthUser;
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(refresh))
        .routes(routes!(logout))
        .routes(routes!(list_sessions))
        .routes(routes!(revoke_session))
}

const MAX_USER_AGENT_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeReason {
    Logout,
    Revoked,
    PasswordChanged,
    PasswordReset,
    Suspended,
    RefreshReused,
}

impl RevokeReason {
    fn as_str(self) -> &'static str {
        match self {
            RevokeReason::Logout => "logout",
            RevokeReason::Revoked => "revoked",
            RevokeReason::PasswordChanged => "password_changed",
            RevokeReason::PasswordReset => "password_reset",
            RevokeReason::Suspended => "suspended",
            RevokeReason::RefreshReused => "refresh_reused",
        }
    }
}

/// Tokens for a session. Not `Debug`: contains tokens.
#[derive(Serialize, ToSchema)]
pub struct TokenResponse {
    pub access_token: String,
    #[schema(example = "Bearer")]
    pub token_type: String,
    /// Seconds until the access token expires.
    pub expires_in: u64,
    /// Exchanged for new tokens with `POST /v1/auth/refresh`. Each refresh
    /// token works once; keep only the newest.
    pub refresh_token: String,
    /// Seconds the refresh token stays valid if unused.
    pub refresh_expires_in: u64,
    pub session_id: Uuid,
    /// The account has a temporary password. Other endpoints refuse requests
    /// until it is changed with `POST /v1/auth/change-password`.
    pub must_change_password: bool,
}

/// Not `Debug`: contains a token.
#[derive(Deserialize, ToSchema)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SessionInfo {
    pub id: Uuid,
    /// RFC 3339.
    pub created_at: String,
    /// RFC 3339: sign-in or the latest refresh.
    pub last_used_at: String,
    pub user_agent: Option<String>,
    /// The session making this request.
    pub current: bool,
}

fn ttl_secs(state: &AppState) -> f64 {
    // Settings hold whole seconds far below f64's exact integer range.
    state.refresh_token_ttl_secs as f64
}

fn token_response(
    state: &AppState,
    tenant: &Tenant,
    user_id: Uuid,
    session_id: Uuid,
    refresh: &RefreshToken,
    must_change_password: bool,
) -> Result<TokenResponse, ApiError> {
    let (access_token, claims) = state
        .tokens
        .issue(user_id, tenant.record.context.tenant_id, session_id)
        .map_err(anyhow::Error::from)?;
    Ok(TokenResponse {
        access_token,
        token_type: "Bearer".to_owned(),
        expires_in: claims.exp - claims.iat,
        refresh_token: refresh.token().to_owned(),
        refresh_expires_in: state.refresh_token_ttl_secs,
        session_id,
        must_change_password,
    })
}

/// Starts a session for a user who has just proved their password.
pub(crate) async fn start(
    state: &AppState,
    tenant: &Tenant,
    user_id: Uuid,
    must_change_password: bool,
    user_agent: Option<&str>,
) -> Result<TokenResponse, ApiError> {
    let session_id = new_id();
    let refresh = RefreshToken::generate();
    let user_agent: Option<String> = user_agent
        .map(str::trim)
        .filter(|agent| !agent.is_empty())
        .map(|agent| agent.chars().take(MAX_USER_AGENT_CHARS).collect());
    sqlx::query(
        "INSERT INTO sessions (id, user_id, refresh_hash, expires_at, user_agent) \
         VALUES ($1, $2, $3, now() + make_interval(secs => $4), $5)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(refresh.hash())
    .bind(ttl_secs(state))
    .bind(user_agent)
    .execute(&tenant.db)
    .await?;
    token_response(
        state,
        tenant,
        user_id,
        session_id,
        &refresh,
        must_change_password,
    )
}

/// Revokes a user's live sessions, except `keep` (the session changing its
/// own password).
pub(crate) async fn revoke_all(
    conn: &mut PgConnection,
    user_id: Uuid,
    reason: RevokeReason,
    keep: Option<Uuid>,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoked_reason = $2 \
         WHERE user_id = $1 AND revoked_at IS NULL AND id IS DISTINCT FROM $3",
    )
    .bind(user_id)
    .bind(reason.as_str())
    .bind(keep)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Exchanges a refresh token for new tokens in the same session.
#[utoipa::path(
    post,
    path = "/v1/auth/refresh",
    tag = "auth",
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "New tokens; the presented refresh token no longer works", body = TokenResponse),
        (status = 401, description = "Unknown, expired, revoked or reused refresh token, or the account is suspended", body = ProblemDetails),
        (status = 429, description = "Too many requests from this network; see Retry-After", body = ProblemDetails)
    )
)]
async fn refresh(
    State(state): State<AppState>,
    client_ip: ClientIp,
    tenant: Tenant,
    Json(request): Json<RefreshRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    state.limits.refresh.check(client_ip).await?;
    let presented = mlms_auth::refresh_token_hash(request.refresh_token.trim());
    let mut tx = tenant.db.begin().await?;
    type Row = (Uuid, Uuid, bool, bool, String);
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.id, s.user_id, s.revoked_at IS NULL AND s.expires_at > now(), \
                u.must_change_password, u.status \
         FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.refresh_hash = $1 FOR UPDATE OF s",
    )
    .bind(&presented)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((session_id, user_id, live, must_change_password, status)) = row else {
        let reused: Option<Uuid> =
            sqlx::query_scalar("SELECT session_id FROM used_refresh_tokens WHERE hash = $1")
                .bind(&presented)
                .fetch_optional(&mut *tx)
                .await?;
        if let Some(session_id) = reused {
            sqlx::query(
                "UPDATE sessions SET revoked_at = now(), revoked_reason = $2 \
                 WHERE id = $1 AND revoked_at IS NULL",
            )
            .bind(session_id)
            .bind(RevokeReason::RefreshReused.as_str())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            tracing::warn!(
                tenant = %tenant.record.context.slug,
                %session_id,
                "refresh token presented twice; session revoked"
            );
        }
        return Err(ApiError::Unauthorized);
    };
    if !live || status != "active" {
        return Err(ApiError::Unauthorized);
    }

    let next = RefreshToken::generate();
    sqlx::query("INSERT INTO used_refresh_tokens (hash, session_id) VALUES ($1, $2)")
        .bind(&presented)
        .bind(session_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE sessions SET refresh_hash = $2, last_used_at = now(), \
         expires_at = now() + make_interval(secs => $3) WHERE id = $1",
    )
    .bind(session_id)
    .bind(next.hash())
    .bind(ttl_secs(&state))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(token_response(
        &state,
        &tenant,
        user_id,
        session_id,
        &next,
        must_change_password,
    )?))
}

/// Ends the session making the request.
#[utoipa::path(
    post,
    path = "/v1/auth/logout",
    tag = "auth",
    security(("bearer" = [])),
    responses(
        (status = 204, description = "Signed out; the session's tokens no longer work"),
        (status = 401, description = "Missing or invalid token, or the session has ended", body = ProblemDetails)
    )
)]
async fn logout(user: AuthUser) -> Result<StatusCode, ApiError> {
    revoke(&user, user.session_id, RevokeReason::Logout).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke(user: &AuthUser, session_id: Uuid, reason: RevokeReason) -> Result<bool, ApiError> {
    let revoked = sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoked_reason = $3 \
         WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(session_id)
    .bind(user.user_id)
    .bind(reason.as_str())
    .execute(&user.tenant.db)
    .await?;
    Ok(revoked.rows_affected() > 0)
}

/// The current user's signed-in sessions, most recently used first.
#[utoipa::path(
    get,
    path = "/v1/me/sessions",
    tag = "auth",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Live sessions", body = [SessionInfo]),
        (status = 401, description = "Missing or invalid token, or the session has ended", body = ProblemDetails)
    )
)]
async fn list_sessions(user: AuthUser) -> Result<Json<Vec<SessionInfo>>, ApiError> {
    let sessions = sqlx::query_as(
        "SELECT id, to_json(created_at) #>> '{}' AS created_at, \
                to_json(last_used_at) #>> '{}' AS last_used_at, user_agent, id = $2 AS current \
         FROM sessions WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now() \
         ORDER BY last_used_at DESC, id",
    )
    .bind(user.user_id)
    .bind(user.session_id)
    .fetch_all(&user.tenant.db)
    .await?;
    Ok(Json(sessions))
}

/// Signs one of the current user's sessions out, e.g. a lost phone.
#[utoipa::path(
    delete,
    path = "/v1/me/sessions/{id}",
    tag = "auth",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Session id")),
    responses(
        (status = 204, description = "Signed out"),
        (status = 401, description = "Missing or invalid token, or the session has ended", body = ProblemDetails),
        (status = 404, description = "No such live session of yours", body = ProblemDetails)
    )
)]
async fn revoke_session(user: AuthUser, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if revoke(&user, id, RevokeReason::Revoked).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound("No such session".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revoke_reasons_match_the_schema() {
        let reasons = [
            RevokeReason::Logout,
            RevokeReason::Revoked,
            RevokeReason::PasswordChanged,
            RevokeReason::PasswordReset,
            RevokeReason::Suspended,
            RevokeReason::RefreshReused,
        ];
        let migration = include_str!("../../../migrations/tenant/20260919000001_sessions.sql");
        for reason in reasons {
            assert!(
                migration.contains(&format!("'{}'", reason.as_str())),
                "{reason:?} missing from the revoked_reason check"
            );
        }
    }
}
