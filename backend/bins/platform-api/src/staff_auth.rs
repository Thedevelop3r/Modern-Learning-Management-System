//! Platform staff sign-in, sessions and the current-staff endpoint
//! (PLAN.md §6). Staff accounts are entirely separate from tenant users:
//! own table, own tokens, own sessions, in the control database.

use axum::Json;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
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
use crate::audit;

const MAX_USER_AGENT_CHARS: usize = 300;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(login))
        .routes(routes!(refresh))
        .routes(routes!(logout))
        .routes(routes!(change_password))
        .routes(routes!(me))
}

/// Not `Debug`: contains a password.
#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    #[schema(format = Password)]
    pub password: String,
}

/// Not `Debug`: contains passwords.
#[derive(Deserialize, ToSchema)]
pub struct ChangePasswordRequest {
    #[schema(format = Password)]
    pub current_password: String,
    #[schema(format = Password, min_length = 12, max_length = 128)]
    pub new_password: String,
}

/// Not `Debug`: contains a token.
#[derive(Deserialize, ToSchema)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

/// Tokens for a platform staff session. Not `Debug`: contains tokens.
#[derive(Serialize, ToSchema)]
pub struct TokenResponse {
    pub access_token: String,
    #[schema(example = "Bearer")]
    pub token_type: String,
    pub expires_in: u64,
    pub refresh_token: String,
    pub refresh_expires_in: u64,
    pub session_id: Uuid,
    pub must_change_password: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub must_change_password: bool,
    /// `admin` (can invite/suspend staff and suspend/reactivate
    /// organisations) or `support` (read-only).
    pub role: String,
}

/// An authenticated platform staff member in a live session of an active
/// account.
pub struct PlatformStaff {
    pub staff_id: Uuid,
    pub session_id: Uuid,
    pub must_change_password: bool,
    /// `admin` or `support`.
    pub role: String,
}

impl PlatformStaff {
    /// Refuses the request unless this account is an admin.
    pub fn require_admin(&self) -> Result<(), ApiError> {
        if self.role == "admin" {
            Ok(())
        } else {
            Err(ApiError::Forbidden(
                "Only admin staff accounts can do this".into(),
            ))
        }
    }
}

impl FromRequestParts<AppState> for PlatformStaff {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;
        let claims = state
            .platform_tokens
            .verify(token)
            .map_err(|_| ApiError::Unauthorized)?;

        let row: Option<(bool, String)> = sqlx::query_as(
            "SELECT p.must_change_password, p.role FROM platform_sessions s \
             JOIN platform_staff p ON p.id = s.staff_id \
             WHERE s.id = $1 AND s.staff_id = $2 AND s.revoked_at IS NULL \
             AND s.expires_at > now() AND p.status = 'active'",
        )
        .bind(claims.sid)
        .bind(claims.sub)
        .fetch_optional(&state.pool)
        .await?;
        let Some((must_change_password, role)) = row else {
            return Err(ApiError::Unauthorized);
        };
        Ok(PlatformStaff {
            staff_id: claims.sub,
            session_id: claims.sid,
            must_change_password,
            role,
        })
    }
}

/// A platform staff member who has replaced any temporary password.
/// Everything except `/v1/platform/me`, `/v1/platform/auth/change-password`
/// and `/v1/platform/auth/logout` requires this, mirroring `lms-api`'s
/// `Access` over `AuthUser`.
pub struct PlatformAccess {
    pub staff: PlatformStaff,
}

impl FromRequestParts<AppState> for PlatformAccess {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let staff = PlatformStaff::from_request_parts(parts, state).await?;
        if staff.must_change_password {
            return Err(ApiError::Forbidden(
                "Change your temporary password to continue".into(),
            ));
        }
        Ok(PlatformAccess { staff })
    }
}

fn ttl_secs(state: &AppState) -> f64 {
    state.platform_refresh_token_ttl_secs as f64
}

fn token_response(
    state: &AppState,
    staff_id: Uuid,
    session_id: Uuid,
    refresh: &RefreshToken,
    must_change_password: bool,
) -> Result<TokenResponse, ApiError> {
    let (access_token, claims) = state
        .platform_tokens
        .issue(staff_id, session_id)
        .map_err(anyhow::Error::from)?;
    Ok(TokenResponse {
        access_token,
        token_type: "Bearer".to_owned(),
        expires_in: claims.exp - claims.iat,
        refresh_token: refresh.token().to_owned(),
        refresh_expires_in: state.platform_refresh_token_ttl_secs,
        session_id,
        must_change_password,
    })
}

pub(crate) async fn start_session(
    state: &AppState,
    staff_id: Uuid,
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
        "INSERT INTO platform_sessions (id, staff_id, refresh_hash, expires_at, user_agent) \
         VALUES ($1, $2, $3, now() + make_interval(secs => $4), $5)",
    )
    .bind(session_id)
    .bind(staff_id)
    .bind(refresh.hash())
    .bind(ttl_secs(state))
    .bind(user_agent)
    .execute(&state.pool)
    .await?;
    token_response(state, staff_id, session_id, &refresh, must_change_password)
}

/// Revokes a staff member's live sessions, except `keep`.
pub(crate) async fn revoke_all(
    conn: &mut PgConnection,
    staff_id: Uuid,
    reason: &str,
    keep: Option<Uuid>,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE platform_sessions SET revoked_at = now(), revoked_reason = $2 \
         WHERE staff_id = $1 AND revoked_at IS NULL AND id IS DISTINCT FROM $3",
    )
    .bind(staff_id)
    .bind(reason)
    .bind(keep)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Signs a platform staff member in.
#[utoipa::path(
    post,
    path = "/v1/platform/auth/login",
    tag = "platform",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Signed in", body = TokenResponse),
        (status = 401, description = "Invalid email or password", body = ProblemDetails),
        (status = 403, description = "Account suspended", body = ProblemDetails),
        (status = 429, description = "Too many attempts, or the address is locked; see Retry-After", body = ProblemDetails)
    )
)]
async fn login(
    State(state): State<AppState>,
    client_ip: ClientIp,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    state.platform_login_limiter.check(client_ip).await?;
    let login = request.email.trim().to_ascii_lowercase();
    crate::throttle::check_lockout(&state.pool, &login).await?;

    let staff: Option<(Uuid, String, String, bool)> = sqlx::query_as(
        "SELECT id, password_hash, status, must_change_password FROM platform_staff \
         WHERE lower(email) = $1",
    )
    .bind(&login)
    .fetch_optional(&state.pool)
    .await?;

    let stored_hash = staff.as_ref().map(|(_, hash, _, _)| hash.clone());
    let password = request.password;
    let password_ok = tokio::task::spawn_blocking(move || {
        mlms_auth::verify_password_or_dummy(&password, stored_hash.as_deref())
    })
    .await
    .map_err(anyhow::Error::from)?;

    let Some((staff_id, _, status, must_change_password)) = staff.filter(|_| password_ok) else {
        crate::throttle::record_failure(&state.pool, &state.rate_limits, &login).await?;
        return Err(ApiError::Unauthorized);
    };
    crate::throttle::clear(&state.pool, &login).await?;
    if status != "active" {
        return Err(ApiError::Forbidden("This account is suspended".into()));
    }

    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok());
    let response = start_session(&state, staff_id, must_change_password, user_agent).await?;
    tracing::info!(%staff_id, session_id = %response.session_id, "platform staff logged in");
    Ok(Json(response))
}

/// Exchanges a refresh token for new tokens in the same session.
#[utoipa::path(
    post,
    path = "/v1/platform/auth/refresh",
    tag = "platform",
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
    Json(request): Json<RefreshRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    state.platform_login_limiter.check(client_ip).await?;
    let presented = mlms_auth::refresh_token_hash(request.refresh_token.trim());
    let mut tx = state.pool.begin().await?;
    type Row = (Uuid, Uuid, bool, bool, String);
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.id, s.staff_id, s.revoked_at IS NULL AND s.expires_at > now(), \
                p.must_change_password, p.status \
         FROM platform_sessions s JOIN platform_staff p ON p.id = s.staff_id \
         WHERE s.refresh_hash = $1 FOR UPDATE OF s",
    )
    .bind(&presented)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((session_id, staff_id, live, must_change_password, status)) = row else {
        let reused: Option<Uuid> = sqlx::query_scalar(
            "SELECT session_id FROM platform_used_refresh_tokens WHERE hash = $1",
        )
        .bind(&presented)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(session_id) = reused {
            sqlx::query(
                "UPDATE platform_sessions SET revoked_at = now(), revoked_reason = 'refresh_reused' \
                 WHERE id = $1 AND revoked_at IS NULL",
            )
            .bind(session_id)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            tracing::warn!(%session_id, "platform refresh token presented twice; session revoked");
        }
        return Err(ApiError::Unauthorized);
    };
    if !live || status != "active" {
        return Err(ApiError::Unauthorized);
    }

    let next = RefreshToken::generate();
    sqlx::query("INSERT INTO platform_used_refresh_tokens (hash, session_id) VALUES ($1, $2)")
        .bind(&presented)
        .bind(session_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE platform_sessions SET refresh_hash = $2, last_used_at = now(), \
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
        staff_id,
        session_id,
        &next,
        must_change_password,
    )?))
}

/// Ends the session making the request.
#[utoipa::path(
    post,
    path = "/v1/platform/auth/logout",
    tag = "platform",
    security(("bearer" = [])),
    responses(
        (status = 204, description = "Signed out"),
        (status = 401, description = "Missing or invalid token, or the session has ended", body = ProblemDetails)
    )
)]
async fn logout(
    State(state): State<AppState>,
    staff: PlatformStaff,
) -> Result<StatusCode, ApiError> {
    sqlx::query(
        "UPDATE platform_sessions SET revoked_at = now(), revoked_reason = 'logout' \
         WHERE id = $1 AND staff_id = $2 AND revoked_at IS NULL",
    )
    .bind(staff.session_id)
    .bind(staff.staff_id)
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Replaces the current staff member's password, including a temporary one.
/// Other sessions of the account are signed out; this one continues.
#[utoipa::path(
    post,
    path = "/v1/platform/auth/change-password",
    tag = "platform",
    security(("bearer" = [])),
    request_body = ChangePasswordRequest,
    responses(
        (status = 204, description = "Password changed"),
        (status = 401, description = "Missing or invalid token, or account suspended", body = ProblemDetails),
        (status = 403, description = "The current password is incorrect", body = ProblemDetails),
        (status = 422, description = "New password too short, too long or unchanged", body = ProblemDetails),
        (status = 429, description = "Too many attempts; see Retry-After", body = ProblemDetails)
    )
)]
async fn change_password(
    State(state): State<AppState>,
    client_ip: ClientIp,
    staff: PlatformStaff,
    Json(request): Json<ChangePasswordRequest>,
) -> Result<StatusCode, ApiError> {
    state.platform_login_limiter.check(client_ip).await?;
    let throttle_key = format!("id:{}", staff.staff_id);
    crate::throttle::check_lockout(&state.pool, &throttle_key).await?;
    let new_len = request.new_password.chars().count();
    if !(12..=128).contains(&new_len) {
        return Err(ApiError::Unprocessable(
            "Passwords must be 12–128 characters".into(),
        ));
    }
    if request.new_password == request.current_password {
        return Err(ApiError::Unprocessable(
            "Choose a password different from the current one".into(),
        ));
    }
    let stored: Option<String> = sqlx::query_scalar(
        "SELECT password_hash FROM platform_staff WHERE id = $1 AND status = 'active'",
    )
    .bind(staff.staff_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(stored) = stored else {
        return Err(ApiError::Unauthorized);
    };
    let current = request.current_password;
    let current_ok =
        tokio::task::spawn_blocking(move || mlms_auth::verify_password(&current, &stored))
            .await
            .map_err(anyhow::Error::from)?;
    if !current_ok {
        crate::throttle::record_failure(&state.pool, &state.rate_limits, &throttle_key).await?;
        return Err(ApiError::Forbidden(
            "The current password is incorrect".into(),
        ));
    }
    crate::throttle::clear(&state.pool, &throttle_key).await?;
    let password_hash = crate::staff::hash_password(request.new_password).await?;

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE platform_staff SET password_hash = $2, must_change_password = false, \
         updated_at = now() WHERE id = $1",
    )
    .bind(staff.staff_id)
    .bind(password_hash)
    .execute(&mut *tx)
    .await?;
    revoke_all(
        &mut tx,
        staff.staff_id,
        "password_changed",
        Some(staff.session_id),
    )
    .await?;
    audit::record(
        &mut tx,
        staff.staff_id,
        "platform_staff.password_changed",
        "platform_staff",
        &staff.staff_id.to_string(),
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The authenticated platform staff member.
#[utoipa::path(
    get,
    path = "/v1/platform/me",
    tag = "platform",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Current staff member", body = Me),
        (status = 401, description = "Missing, invalid or foreign token, or the session has ended", body = ProblemDetails)
    )
)]
async fn me(State(state): State<AppState>, staff: PlatformStaff) -> Result<Json<Me>, ApiError> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT email, display_name FROM platform_staff WHERE id = $1 AND status = 'active'",
    )
    .bind(staff.staff_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((email, display_name)) = row else {
        return Err(ApiError::Unauthorized);
    };
    Ok(Json(Me {
        id: staff.staff_id,
        email,
        display_name,
        must_change_password: staff.must_change_password,
        role: staff.role,
    }))
}
