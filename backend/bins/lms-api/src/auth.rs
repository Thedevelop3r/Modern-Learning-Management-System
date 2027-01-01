//! Login, password changes and the current-user endpoint (PLAN.md §8).

use axum::Json;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use mlms_http_common::rate_limit::ClientIp;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts;
use crate::audit;
use crate::sessions::{self, RevokeReason, TokenResponse};
use crate::tenant::Tenant;
use crate::throttle;
use crate::two_factor::{self, TwoFactorChallenge};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(login))
        .routes(routes!(change_password))
        .routes(routes!(me))
}

/// Not `Debug`: contains a password.
#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    /// Email address or username (`email` is accepted as the field name too).
    #[serde(alias = "email")]
    #[schema(example = "sara.khan@hps.edu.pk")]
    pub login: String,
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

/// Tokens, or a challenge for an account with two-factor authentication.
/// Not `Debug`: contains tokens.
#[derive(Serialize, ToSchema)]
#[serde(untagged)]
pub enum LoginResponse {
    Tokens(TokenResponse),
    TwoFactor(TwoFactorChallenge),
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub id: Uuid,
    /// `null` for accounts that sign in with a username only.
    pub email: Option<String>,
    pub username: Option<String>,
    pub display_name: String,
    pub must_change_password: bool,
    pub two_factor_enabled: bool,
    /// The account's permissions require two-factor authentication and it
    /// is off; most endpoints refuse requests until it is on.
    pub two_factor_required: bool,
    pub avatar_url: Option<String>,
    pub roles: Vec<String>,
    /// Effective permissions at any scope, for deciding what clients show.
    /// Requests are still authorised against the specific resource.
    pub permissions: Vec<String>,
    pub organization: OrganizationSummary,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrganizationSummary {
    pub slug: String,
    pub name: String,
}

/// An authenticated user of the tenant resolved for this request, in a live
/// session of an active account.
pub struct AuthUser {
    pub user_id: Uuid,
    pub session_id: Uuid,
    /// The account has a temporary password; most endpoints refuse requests.
    pub must_change_password: bool,
    pub tenant: Tenant,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let tenant = Tenant::from_request_parts(parts, state).await?;
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;
        let claims = state
            .tokens
            .verify(token)
            .map_err(|_| ApiError::Unauthorized)?;

        // A token issued by one organisation is never valid at another.
        if claims.tid != tenant.record.context.tenant_id.as_uuid() {
            return Err(ApiError::Unauthorized);
        }
        // Signed out, revoked, or the account suspended since the token was issued.
        let must_change_password: Option<bool> = sqlx::query_scalar(
            "SELECT u.must_change_password FROM sessions s JOIN users u ON u.id = s.user_id \
             WHERE s.id = $1 AND s.user_id = $2 AND s.revoked_at IS NULL \
             AND s.expires_at > now() AND u.status = 'active'",
        )
        .bind(claims.sid)
        .bind(claims.sub)
        .fetch_optional(&tenant.db)
        .await?;
        let Some(must_change_password) = must_change_password else {
            return Err(ApiError::Unauthorized);
        };
        Ok(AuthUser {
            user_id: claims.sub,
            session_id: claims.sid,
            must_change_password,
            tenant,
        })
    }
}

/// Signs in with an email address or username and password, starting a session.
#[utoipa::path(
    post,
    path = "/v1/auth/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Signed in, or a challenge to complete with POST /v1/auth/login/two-factor", body = LoginResponse),
        (status = 401, description = "Invalid login or password", body = ProblemDetails),
        (status = 403, description = "Account suspended", body = ProblemDetails),
        (status = 429, description = "Too many attempts from this network, or the login name is locked after repeated failures; see Retry-After", body = ProblemDetails)
    )
)]
async fn login(
    State(state): State<AppState>,
    client_ip: ClientIp,
    tenant: Tenant,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, ApiError> {
    state.limits.login.check(client_ip).await?;
    let login = request.login.trim().to_ascii_lowercase();
    throttle::check_lockout(&tenant.db, &login).await?;
    // Usernames can't contain '@', so at most one row matches.
    let user: Option<(Uuid, String, String, bool)> = sqlx::query_as(
        "SELECT id, password_hash, status, must_change_password FROM users \
         WHERE lower(email) = $1 OR username = $1",
    )
    .bind(&login)
    .fetch_optional(&tenant.db)
    .await?;

    let stored_hash = user.as_ref().map(|(_, hash, _, _)| hash.clone());
    let password = request.password;
    let password_ok = tokio::task::spawn_blocking(move || {
        mlms_auth::verify_password_or_dummy(&password, stored_hash.as_deref())
    })
    .await
    .map_err(anyhow::Error::from)?;

    let Some((user_id, _, status, must_change_password)) = user.filter(|_| password_ok) else {
        throttle::record_failure(&tenant.db, &state.limits, &login).await?;
        return Err(ApiError::Unauthorized);
    };
    throttle::clear(&tenant.db, &login).await?;
    if status != "active" {
        return Err(ApiError::Forbidden("This account is suspended".into()));
    }

    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok());
    if two_factor::enabled(&tenant.db, user_id).await? {
        let challenge = two_factor::start_challenge(&tenant.db, user_id, user_agent).await?;
        return Ok(Json(LoginResponse::TwoFactor(challenge)));
    }
    let response =
        sessions::start(&state, &tenant, user_id, must_change_password, user_agent).await?;
    tracing::info!(
        tenant = %tenant.record.context.slug,
        %user_id,
        session_id = %response.session_id,
        "user logged in"
    );
    Ok(Json(LoginResponse::Tokens(response)))
}

/// Replaces the current user's password, including a temporary one. Other
/// sessions of the account are signed out; this one continues.
#[utoipa::path(
    post,
    path = "/v1/auth/change-password",
    tag = "auth",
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
    user: AuthUser,
    Json(request): Json<ChangePasswordRequest>,
) -> Result<StatusCode, ApiError> {
    state.limits.login.check(client_ip).await?;
    let throttle_key = throttle::user_key(user.user_id);
    throttle::check_lockout(&user.tenant.db, &throttle_key).await?;
    accounts::check_new_password(&request.new_password)?;
    if request.new_password == request.current_password {
        return Err(ApiError::Unprocessable(
            "Choose a password different from the current one".into(),
        ));
    }
    let db = &user.tenant.db;
    let stored: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1 AND status = 'active'")
            .bind(user.user_id)
            .fetch_optional(db)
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
        throttle::record_failure(db, &state.limits, &throttle_key).await?;
        return Err(ApiError::Forbidden(
            "The current password is incorrect".into(),
        ));
    }
    throttle::clear(db, &throttle_key).await?;
    let password_hash = accounts::hash_password(request.new_password).await?;

    let mut tx = db.begin().await?;
    sqlx::query(
        "UPDATE users SET password_hash = $2, must_change_password = false, updated_at = now() \
         WHERE id = $1",
    )
    .bind(user.user_id)
    .bind(password_hash)
    .execute(&mut *tx)
    .await?;
    sessions::revoke_all(
        &mut tx,
        user.user_id,
        RevokeReason::PasswordChanged,
        Some(user.session_id),
    )
    .await?;
    audit::record(
        &mut tx,
        user.user_id,
        "user.password_changed",
        "user",
        &user.user_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The authenticated user and their organisation.
#[utoipa::path(
    get,
    path = "/v1/me",
    tag = "auth",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Current user", body = Me),
        (status = 401, description = "Missing, invalid or foreign token, or the session has ended", body = ProblemDetails)
    )
)]
async fn me(State(state): State<AppState>, user: AuthUser) -> Result<Json<Me>, ApiError> {
    let db = &user.tenant.db;
    let row: Option<(Option<String>, Option<String>, String, bool, Option<String>)> = sqlx::query_as(
        "SELECT email, username, display_name, must_change_password, avatar_key FROM users \
         WHERE id = $1 AND status = 'active'",
    )
    .bind(user.user_id)
    .fetch_optional(db)
    .await?;
    let Some((email, username, display_name, must_change_password, avatar_key)) = row else {
        return Err(ApiError::Unauthorized);
    };

    let roles: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT role FROM role_assignments WHERE user_id = $1 ORDER BY role",
    )
    .bind(user.user_id)
    .fetch_all(db)
    .await?;

    let grants = crate::authz::load_grants(db, user.user_id).await?;
    let permissions = mlms_rbac::effective_permissions(&grants)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let two_factor_enabled = two_factor::enabled(db, user.user_id).await?;
    let two_factor_required =
        state.require_admin_two_factor && two_factor::admin_grants(&grants) && !two_factor_enabled;
    let avatar_url = avatar_key.map(|_| format!("/v1/users/{}/avatar", user.user_id));

    let record = &user.tenant.record;
    Ok(Json(Me {
        id: user.user_id,
        email,
        username,
        display_name,
        must_change_password,
        two_factor_enabled,
        two_factor_required,
        avatar_url,
        roles,
        permissions,
        organization: OrganizationSummary {
            slug: record.context.slug.clone(),
            name: record.name.clone(),
        },
    }))
}
