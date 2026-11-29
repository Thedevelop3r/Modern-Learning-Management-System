//! Two-factor authentication with an authenticator app (PLAN.md §8).
//!
//! A user sets up a TOTP secret, confirms it with a code and receives
//! single-use recovery codes. Signing in to such an account then takes two
//! steps: the password returns a short-lived challenge, and a code completes
//! it. Accounts that can change organisation settings, roles or other users
//! must turn it on when `auth.require_admin_two_factor` is set; until then
//! `Access` refuses their requests.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_auth::totp::{self, TotpSecret};
use mlms_auth::{RefreshToken, refresh_token_hash};
use mlms_core::new_id;
use mlms_http_common::rate_limit::ClientIp;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Grant, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::auth::AuthUser;
use crate::authz::{self, Access};
use crate::sessions::{self, TokenResponse};
use crate::tenant::Tenant;
use crate::throttle;

const CHALLENGE_TTL_SECS: u64 = 300;
const MAX_USER_AGENT_CHARS: usize = 300;
const WRONG_CODE: &str = "That code isn't right. Check the time on your device and try again.";
/// Holding any of these at any scope requires two-factor authentication.
const ADMIN_PERMISSIONS: &[&str] = &[
    keys::ORG_SETTINGS_MANAGE,
    keys::ROLE_ASSIGN,
    keys::USER_MANAGE,
];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(complete_login))
        .routes(routes!(status, disable))
        .routes(routes!(setup))
        .routes(routes!(confirm))
        .routes(routes!(regenerate_recovery_codes))
        .routes(routes!(reset_for_user))
}

/// Returned by `POST /v1/auth/login` for accounts with two-factor
/// authentication. Not `Debug`: contains a token.
#[derive(Serialize, ToSchema)]
pub struct TwoFactorChallenge {
    /// Always `true`: send a code to `POST /v1/auth/login/two-factor`.
    pub two_factor_required: bool,
    pub challenge: String,
    /// Seconds the challenge stays valid.
    pub expires_in: u64,
}

/// Not `Debug`: contains a code.
#[derive(Deserialize, ToSchema)]
pub struct CompleteLoginRequest {
    pub challenge: String,
    /// A 6-digit code from the authenticator app, or a recovery code.
    pub code: String,
}

/// Not `Debug`: contains a code.
#[derive(Deserialize, ToSchema)]
pub struct CodeRequest {
    /// A 6-digit code from the authenticator app.
    pub code: String,
}

/// Not `Debug`: contains a password.
#[derive(Deserialize, ToSchema)]
pub struct PasswordRequest {
    #[schema(format = Password)]
    pub password: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TwoFactorStatus {
    pub enabled: bool,
    /// The account's permissions require two-factor authentication and it is
    /// off; most endpoints refuse requests until it is on.
    pub required: bool,
    pub recovery_codes_left: i64,
}

/// Not `Debug`: contains the secret.
#[derive(Serialize, ToSchema)]
pub struct TwoFactorSetup {
    /// Base32, for typing into an authenticator app.
    pub secret: String,
    /// `otpauth://` URI, for a QR code.
    pub otpauth_uri: String,
}

/// Not `Debug`: contains credentials.
#[derive(Serialize, ToSchema)]
pub struct RecoveryCodes {
    /// Shown only in this response. Each works once in place of an app code.
    pub recovery_codes: Vec<String>,
}

/// Whether these grants make two-factor authentication mandatory.
pub fn admin_grants(grants: &[Grant]) -> bool {
    ADMIN_PERMISSIONS
        .iter()
        .any(|permission| mlms_rbac::holds_anywhere(grants, permission))
}

/// Whether the user has confirmed an authenticator app.
pub async fn enabled(db: &PgPool, user_id: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_totp WHERE user_id = $1 AND confirmed_at IS NOT NULL)",
    )
    .bind(user_id)
    .fetch_one(db)
    .await?)
}

/// Whether the user must turn two-factor authentication on before continuing.
pub async fn required(
    state: &AppState,
    db: &PgPool,
    user_id: Uuid,
    grants: &[Grant],
) -> Result<bool, ApiError> {
    Ok(state.require_admin_two_factor && admin_grants(grants) && !enabled(db, user_id).await?)
}

/// Records a correct password for an account with two-factor authentication.
pub(crate) async fn start_challenge(
    db: &PgPool,
    user_id: Uuid,
    user_agent: Option<&str>,
) -> Result<TwoFactorChallenge, ApiError> {
    let token = RefreshToken::generate();
    let user_agent: Option<String> =
        user_agent.map(|agent| agent.chars().take(MAX_USER_AGENT_CHARS).collect());
    sqlx::query("DELETE FROM login_challenges WHERE user_id = $1 AND expires_at <= now()")
        .bind(user_id)
        .execute(db)
        .await?;
    sqlx::query(
        "INSERT INTO login_challenges (id, user_id, token_hash, user_agent, expires_at) \
         VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5))",
    )
    .bind(new_id())
    .bind(user_id)
    .bind(token.hash())
    .bind(user_agent)
    .bind(CHALLENGE_TTL_SECS as f64)
    .execute(db)
    .await?;
    Ok(TwoFactorChallenge {
        two_factor_required: true,
        challenge: token.token().to_owned(),
        expires_in: CHALLENGE_TTL_SECS,
    })
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn open_secret(state: &AppState, sealed: &str) -> Result<TotpSecret, ApiError> {
    state
        .secrets
        .open(sealed)
        .map(TotpSecret::from_bytes)
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("opening a TOTP secret: {err}")))
}

fn lockout_key(user_id: Uuid) -> String {
    format!("2fa:{user_id}")
}

/// Checks an app code (each time step works once) or, if `allow_recovery`,
/// an unused recovery code, which is then spent.
async fn check_code(
    state: &AppState,
    db: &PgPool,
    user_id: Uuid,
    code: &str,
    allow_recovery: bool,
) -> Result<bool, ApiError> {
    let row: Option<(String, Option<i64>)> = sqlx::query_as(
        "SELECT secret_sealed, last_used_step FROM user_totp \
         WHERE user_id = $1 AND confirmed_at IS NOT NULL",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let Some((sealed, last_used_step)) = row else {
        return Ok(false);
    };

    if let Some(step) = open_secret(state, &sealed)?.verify(code, now_secs(), last_used_step) {
        // Conditional, so two requests with the same code can't both pass.
        let updated = sqlx::query(
            "UPDATE user_totp SET last_used_step = $2 \
             WHERE user_id = $1 AND (last_used_step IS NULL OR last_used_step < $2)",
        )
        .bind(user_id)
        .bind(step)
        .execute(db)
        .await?;
        return Ok(updated.rows_affected() == 1);
    }
    if !allow_recovery {
        return Ok(false);
    }

    let normalised = totp::normalise_recovery_code(code);
    if normalised.is_empty() || normalised.len() > 64 {
        return Ok(false);
    }
    let spent = sqlx::query(
        "UPDATE recovery_codes SET used_at = now() \
         WHERE user_id = $1 AND code_hash = $2 AND used_at IS NULL",
    )
    .bind(user_id)
    .bind(refresh_token_hash(&normalised))
    .execute(db)
    .await?;
    if spent.rows_affected() == 0 {
        return Ok(false);
    }
    let mut conn = db.acquire().await?;
    audit::record(
        &mut conn,
        user_id,
        "user.recovery_code_used",
        "user",
        &user_id.to_string(),
        json!({}),
    )
    .await?;
    Ok(true)
}

/// Replaces the user's recovery codes and returns the new ones.
async fn replace_recovery_codes(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<String>, ApiError> {
    let codes = totp::generate_recovery_codes();
    let hashes: Vec<Vec<u8>> = codes
        .iter()
        .map(|code| refresh_token_hash(&totp::normalise_recovery_code(code)))
        .collect();
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("INSERT INTO recovery_codes (user_id, code_hash) SELECT $1, unnest($2::bytea[])")
        .bind(user_id)
        .bind(hashes)
        .execute(&mut *conn)
        .await?;
    Ok(codes)
}

/// Completes a sign-in with a code from the authenticator app or a recovery code.
#[utoipa::path(
    post,
    path = "/v1/auth/login/two-factor",
    tag = "auth",
    request_body = CompleteLoginRequest,
    responses(
        (status = 200, description = "Signed in", body = TokenResponse),
        (status = 401, description = "Unknown, expired or used challenge, or a wrong code", body = ProblemDetails),
        (status = 403, description = "Account suspended", body = ProblemDetails),
        (status = 429, description = "Too many attempts; see Retry-After", body = ProblemDetails)
    )
)]
async fn complete_login(
    State(state): State<AppState>,
    client_ip: ClientIp,
    tenant: Tenant,
    Json(request): Json<CompleteLoginRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    state.limits.login.check(client_ip).await?;
    let db = &tenant.db;
    let pending: Option<(Uuid, Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, user_id, user_agent FROM login_challenges \
         WHERE token_hash = $1 AND expires_at > now()",
    )
    .bind(refresh_token_hash(request.challenge.trim()))
    .fetch_optional(db)
    .await?;
    let Some((challenge_id, user_id, user_agent)) = pending else {
        return Err(ApiError::Unauthorized);
    };

    let key = lockout_key(user_id);
    throttle::check_lockout(db, &key).await?;
    if !check_code(&state, db, user_id, &request.code, true).await? {
        throttle::record_failure(db, &state.limits, &key).await?;
        return Err(ApiError::Unauthorized);
    }
    // Single use: of two completions racing with one challenge, one fails here.
    let taken = sqlx::query("DELETE FROM login_challenges WHERE id = $1")
        .bind(challenge_id)
        .execute(db)
        .await?;
    if taken.rows_affected() == 0 {
        return Err(ApiError::Unauthorized);
    }
    throttle::clear(db, &key).await?;

    let must_change_password: Option<bool> = sqlx::query_scalar(
        "SELECT must_change_password FROM users WHERE id = $1 AND status = 'active'",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let Some(must_change_password) = must_change_password else {
        return Err(ApiError::Forbidden("This account is suspended".into()));
    };
    let response = sessions::start(
        &state,
        &tenant,
        user_id,
        must_change_password,
        user_agent.as_deref(),
    )
    .await?;
    tracing::info!(
        tenant = %tenant.record.context.slug,
        %user_id,
        session_id = %response.session_id,
        "user logged in with a second factor"
    );
    Ok(Json(response))
}

#[utoipa::path(
    get,
    path = "/v1/me/two-factor",
    tag = "auth",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Two-factor authentication for the current user", body = TwoFactorStatus),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails)
    )
)]
async fn status(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<TwoFactorStatus>, ApiError> {
    let db = &user.tenant.db;
    let grants = authz::load_grants(db, user.user_id).await?;
    let enabled = enabled(db, user.user_id).await?;
    let recovery_codes_left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM recovery_codes WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(user.user_id)
    .fetch_one(db)
    .await?;
    Ok(Json(TwoFactorStatus {
        enabled,
        required: state.require_admin_two_factor && admin_grants(&grants) && !enabled,
        recovery_codes_left,
    }))
}

/// Creates a new secret for an authenticator app, replacing an unconfirmed one.
#[utoipa::path(
    post,
    path = "/v1/me/two-factor/setup",
    tag = "auth",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Add this to the app, then confirm with a code", body = TwoFactorSetup),
        (status = 409, description = "Two-factor authentication is already on", body = ProblemDetails)
    )
)]
async fn setup(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<TwoFactorSetup>, ApiError> {
    let db = &user.tenant.db;
    let (email, username): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT email, username FROM users WHERE id = $1")
            .bind(user.user_id)
            .fetch_one(db)
            .await?;

    let secret = TotpSecret::generate();
    let saved = sqlx::query(
        "INSERT INTO user_totp (user_id, secret_sealed) VALUES ($1, $2) \
         ON CONFLICT (user_id) DO UPDATE SET secret_sealed = EXCLUDED.secret_sealed, \
             last_used_step = NULL, created_at = now() \
         WHERE user_totp.confirmed_at IS NULL",
    )
    .bind(user.user_id)
    .bind(state.secrets.seal(secret.as_bytes()))
    .execute(db)
    .await?;
    if saved.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "Two-factor authentication is already on".into(),
        ));
    }

    let account = email
        .or(username)
        .unwrap_or_else(|| user.user_id.to_string());
    Ok(Json(TwoFactorSetup {
        secret: secret.base32(),
        otpauth_uri: secret.otpauth_uri(&user.tenant.record.name, &account),
    }))
}

/// Turns two-factor authentication on with a code from the newly set-up app.
#[utoipa::path(
    post,
    path = "/v1/me/two-factor/confirm",
    tag = "auth",
    security(("bearer" = [])),
    request_body = CodeRequest,
    responses(
        (status = 200, description = "On; keep the recovery codes somewhere safe", body = RecoveryCodes),
        (status = 409, description = "Not set up, or already on", body = ProblemDetails),
        (status = 422, description = "Wrong code", body = ProblemDetails),
        (status = 429, description = "Too many attempts; see Retry-After", body = ProblemDetails)
    )
)]
async fn confirm(
    State(state): State<AppState>,
    client_ip: ClientIp,
    user: AuthUser,
    Json(request): Json<CodeRequest>,
) -> Result<Json<RecoveryCodes>, ApiError> {
    state.limits.login.check(client_ip).await?;
    let db = &user.tenant.db;
    let key = lockout_key(user.user_id);
    throttle::check_lockout(db, &key).await?;

    let sealed: Option<String> = sqlx::query_scalar(
        "SELECT secret_sealed FROM user_totp WHERE user_id = $1 AND confirmed_at IS NULL",
    )
    .bind(user.user_id)
    .fetch_optional(db)
    .await?;
    let Some(sealed) = sealed else {
        return Err(ApiError::Conflict(
            "Set up two-factor authentication first, or it is already on".into(),
        ));
    };
    let Some(step) = open_secret(&state, &sealed)?.verify(&request.code, now_secs(), None) else {
        throttle::record_failure(db, &state.limits, &key).await?;
        return Err(ApiError::Unprocessable(WRONG_CODE.into()));
    };

    let mut tx = db.begin().await?;
    let confirmed = sqlx::query(
        "UPDATE user_totp SET confirmed_at = now(), last_used_step = $2 \
         WHERE user_id = $1 AND confirmed_at IS NULL",
    )
    .bind(user.user_id)
    .bind(step)
    .execute(&mut *tx)
    .await?;
    if confirmed.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "Two-factor authentication is already on".into(),
        ));
    }
    let recovery_codes = replace_recovery_codes(&mut tx, user.user_id).await?;
    audit::record(
        &mut tx,
        user.user_id,
        "user.two_factor_enabled",
        "user",
        &user.user_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    throttle::clear(db, &key).await?;
    Ok(Json(RecoveryCodes { recovery_codes }))
}

/// Replaces the recovery codes; the old ones stop working.
#[utoipa::path(
    post,
    path = "/v1/me/two-factor/recovery-codes",
    tag = "auth",
    security(("bearer" = [])),
    request_body = CodeRequest,
    responses(
        (status = 200, description = "New recovery codes", body = RecoveryCodes),
        (status = 409, description = "Two-factor authentication is off", body = ProblemDetails),
        (status = 422, description = "Wrong code", body = ProblemDetails),
        (status = 429, description = "Too many attempts; see Retry-After", body = ProblemDetails)
    )
)]
async fn regenerate_recovery_codes(
    State(state): State<AppState>,
    client_ip: ClientIp,
    user: AuthUser,
    Json(request): Json<CodeRequest>,
) -> Result<Json<RecoveryCodes>, ApiError> {
    state.limits.login.check(client_ip).await?;
    let db = &user.tenant.db;
    if !enabled(db, user.user_id).await? {
        return Err(ApiError::Conflict(
            "Two-factor authentication is off".into(),
        ));
    }
    let key = lockout_key(user.user_id);
    throttle::check_lockout(db, &key).await?;
    if !check_code(&state, db, user.user_id, &request.code, false).await? {
        throttle::record_failure(db, &state.limits, &key).await?;
        return Err(ApiError::Unprocessable(WRONG_CODE.into()));
    }
    throttle::clear(db, &key).await?;

    let mut tx = db.begin().await?;
    let recovery_codes = replace_recovery_codes(&mut tx, user.user_id).await?;
    audit::record(
        &mut tx,
        user.user_id,
        "user.recovery_codes_regenerated",
        "user",
        &user.user_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(RecoveryCodes { recovery_codes }))
}

/// Turns two-factor authentication off, after checking the password.
#[utoipa::path(
    delete,
    path = "/v1/me/two-factor",
    tag = "auth",
    security(("bearer" = [])),
    request_body = PasswordRequest,
    responses(
        (status = 204, description = "Off"),
        (status = 403, description = "Wrong password", body = ProblemDetails),
        (status = 409, description = "Already off, or required for this account", body = ProblemDetails),
        (status = 429, description = "Too many attempts; see Retry-After", body = ProblemDetails)
    )
)]
async fn disable(
    State(state): State<AppState>,
    client_ip: ClientIp,
    user: AuthUser,
    Json(request): Json<PasswordRequest>,
) -> Result<StatusCode, ApiError> {
    state.limits.login.check(client_ip).await?;
    let db = &user.tenant.db;
    if !enabled(db, user.user_id).await? {
        return Err(ApiError::Conflict(
            "Two-factor authentication is off".into(),
        ));
    }
    let grants = authz::load_grants(db, user.user_id).await?;
    if state.require_admin_two_factor && admin_grants(&grants) {
        return Err(ApiError::Conflict(
            "Your permissions require two-factor authentication".into(),
        ));
    }

    let key = throttle::user_key(user.user_id);
    throttle::check_lockout(db, &key).await?;
    let stored: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.user_id)
        .fetch_one(db)
        .await?;
    let password = request.password;
    let password_ok =
        tokio::task::spawn_blocking(move || mlms_auth::verify_password(&password, &stored))
            .await
            .map_err(anyhow::Error::from)?;
    if !password_ok {
        throttle::record_failure(db, &state.limits, &key).await?;
        return Err(ApiError::Forbidden("The password is incorrect".into()));
    }
    throttle::clear(db, &key).await?;

    let mut tx = db.begin().await?;
    remove_second_factor(&mut tx, user.user_id).await?;
    audit::record(
        &mut tx,
        user.user_id,
        "user.two_factor_disabled",
        "user",
        &user.user_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Turns off two-factor authentication for someone who lost their device.
#[utoipa::path(
    delete,
    path = "/v1/users/{id}/two-factor",
    tag = "people",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 204, description = "Off; the user signs in with their password and sets it up again"),
        (status = 403, description = "Missing user.manage, or the account has permissions you lack", body = ProblemDetails),
        (status = 404, description = "No such account, or two-factor authentication is off", body = ProblemDetails),
        (status = 409, description = "Your own account", body = ProblemDetails)
    )
)]
async fn reset_for_user(access: Access, Path(user_id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if user_id == access.user_id() {
        return Err(ApiError::Conflict(
            "Turn off your own two-factor authentication in your settings".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    crate::staff::check_manageable(&access, &mut tx, user_id).await?;
    if !remove_second_factor(&mut tx, user_id).await? {
        return Err(ApiError::NotFound(
            "Two-factor authentication is off for this account".into(),
        ));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "user.two_factor_reset",
        "user",
        &user_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the user's secret, recovery codes and pending sign-ins. Returns
/// whether a secret existed.
async fn remove_second_factor(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, ApiError> {
    let removed = sqlx::query("DELETE FROM user_totp WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM login_challenges WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    Ok(removed.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use mlms_rbac::ScopeType;

    use super::*;

    #[test]
    fn admin_permissions_require_two_factor() {
        let grant = |permission: &str| Grant {
            permissions: vec![permission.to_owned()],
            scope_type: ScopeType::Organization,
            scope_id: None,
        };
        assert!(admin_grants(&[grant(keys::USER_MANAGE)]));
        assert!(admin_grants(&[grant(mlms_rbac::ALL)]));
        assert!(!admin_grants(&[grant(keys::GRADE_EDIT)]));
        assert!(!admin_grants(&[]));
    }
}
