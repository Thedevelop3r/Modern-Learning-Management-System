//! Applicant accounts on an organisation's admission portal
//! (docs/plans/0001-signup-admissions-mail.md §3.4): sign up with your own
//! email or a development fake inbox, verify with a 6-digit code, sign in,
//! reset a forgotten password, then apply, follow and withdraw your own
//! applications.
//!
//! Applicants are not users of the organisation: no roles, no LMS access.
//! Their sessions are signed with a key derived from (never equal to) the
//! organisation sign-in key, so an applicant token is refused everywhere an
//! LMS token is expected and the other way round. Each token carries the
//! applicant's `token_epoch`; a password reset changes it, ending every
//! session at once.

use std::time::Duration;

use axum::Json;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use mlms_core::new_id;
use mlms_fakemail::{CreatedVia, NewFakeMailbox};
use mlms_http_common::rate_limit::ClientIp;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts::{check_new_password, hash_password, normalise_email};
use crate::admission_mail;
use crate::admissions::{
    DocumentUpload, RequestDocumentUploadBody, normalise_applicant_name, presign_document,
};
use crate::portal::{self, FormField};
use crate::students::{is_calendar_date, normalise_phone};
use crate::tenant::Tenant;

const CODE_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_CODE_ATTEMPTS: i32 = 5;
const MIN_RESEND_SECS: i64 = 60;
const MAX_CODE_SENDS: i32 = 5;
pub const SESSION_TTL: Duration = Duration::from_secs(8 * 3600);
const WRONG_CODE: &str = "That code is wrong or has expired. Ask for a new one.";

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(signup))
        .routes(routes!(verify))
        .routes(routes!(resend_code))
        .routes(routes!(login))
        .routes(routes!(forgot_password))
        .routes(routes!(reset_password))
        .routes(routes!(me))
        .routes(routes!(my_applications, apply))
        .routes(routes!(my_application))
        .routes(routes!(withdraw))
        .routes(routes!(upload_document))
}

/// The session key for applicants: derived from the organisation sign-in
/// secret, so it never needs its own setting and never equals it.
pub fn token_keys(auth_jwt_secret: &str) -> mlms_auth::PlatformTokenKeys {
    mlms_auth::PlatformTokenKeys::new(
        format!("{auth_jwt_secret}:applicant").as_bytes(),
        SESSION_TTL,
    )
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Applicant {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    /// The address is a development fake inbox; read it at `/fake-email`.
    pub uses_fake_email: bool,
    pub email_verified: bool,
    pub created_at: String,
}

const APPLICANT_COLUMNS: &str = "id, email, display_name, uses_fake_email, \
    email_verified_at IS NOT NULL AS email_verified, to_json(created_at) #>> '{}' AS created_at";

async fn applicant_by_id(conn: &mut PgConnection, id: Uuid) -> Result<Option<Applicant>, ApiError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {APPLICANT_COLUMNS} FROM applicants WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// A signed-in, verified applicant of this request's organisation.
pub struct ApplicantSession {
    pub applicant: Applicant,
    pub tenant: Tenant,
}

impl FromRequestParts<AppState> for ApplicantSession {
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
            .applicant_tokens
            .verify(token)
            .map_err(|_| ApiError::Unauthorized)?;
        let mut conn = tenant.db.acquire().await?;
        let current: Option<bool> = sqlx::query_scalar(
            "SELECT email_verified_at IS NOT NULL FROM applicants \
             WHERE id = $1 AND token_epoch = $2",
        )
        .bind(claims.sub)
        .bind(claims.sid)
        .fetch_optional(&mut *conn)
        .await?;
        match current {
            None => return Err(ApiError::Unauthorized),
            Some(false) => {
                return Err(ApiError::Forbidden(
                    "Verify your email address to continue".into(),
                ));
            }
            Some(true) => {}
        }
        let applicant = applicant_by_id(&mut conn, claims.sub)
            .await?
            .ok_or(ApiError::Unauthorized)?;
        drop(conn);
        Ok(Self { applicant, tenant })
    }
}

/// Not `Debug`: carries a token.
#[derive(Serialize, ToSchema)]
pub struct ApplicantSessionResponse {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: u64,
    pub applicant: Applicant,
}

fn issue(
    state: &AppState,
    applicant: Applicant,
    epoch: Uuid,
) -> Result<ApplicantSessionResponse, ApiError> {
    let (access_token, claims) = state
        .applicant_tokens
        .issue(applicant.id, epoch)
        .map_err(anyhow::Error::from)?;
    Ok(ApplicantSessionResponse {
        access_token,
        token_type: "Bearer",
        expires_in: claims.exp.saturating_sub(claims.iat),
        applicant,
    })
}

fn code_hash(applicant_id: Uuid, code: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(applicant_id.as_bytes());
    hasher.update(code.trim().as_bytes());
    hasher.finalize().to_vec()
}

fn new_code() -> String {
    format!("{:06}", rand::random_range(0..1_000_000u32))
}

/// Stores a fresh code for `purpose`, replacing any earlier one.
async fn store_code(
    conn: &mut PgConnection,
    applicant_id: Uuid,
    purpose: &str,
) -> Result<String, ApiError> {
    let code = new_code();
    sqlx::query(
        "INSERT INTO applicant_codes (applicant_id, purpose, code_hash, expires_at) \
         VALUES ($1, $2, $3, now() + make_interval(secs => $4)) \
         ON CONFLICT (applicant_id, purpose) DO UPDATE SET code_hash = $3, \
           expires_at = now() + make_interval(secs => $4), attempts = 0, \
           send_count = applicant_codes.send_count + 1, sent_at = now()",
    )
    .bind(applicant_id)
    .bind(purpose)
    .bind(code_hash(applicant_id, &code))
    .bind(CODE_TTL.as_secs() as f64)
    .execute(&mut *conn)
    .await?;
    Ok(code)
}

/// Checks and uses up a code. Wrong guesses count; five end it.
async fn consume_code(
    conn: &mut PgConnection,
    applicant_id: Uuid,
    purpose: &str,
    code: &str,
) -> Result<bool, ApiError> {
    let stored: Option<(Vec<u8>, i32)> = sqlx::query_as(
        "SELECT code_hash, attempts FROM applicant_codes \
         WHERE applicant_id = $1 AND purpose = $2 AND expires_at > now() FOR UPDATE",
    )
    .bind(applicant_id)
    .bind(purpose)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((hash, attempts)) = stored else {
        return Ok(false);
    };
    if attempts >= MAX_CODE_ATTEMPTS {
        return Ok(false);
    }
    if hash == code_hash(applicant_id, code) {
        sqlx::query("DELETE FROM applicant_codes WHERE applicant_id = $1 AND purpose = $2")
            .bind(applicant_id)
            .bind(purpose)
            .execute(&mut *conn)
            .await?;
        Ok(true)
    } else {
        sqlx::query(
            "UPDATE applicant_codes SET attempts = attempts + 1 \
             WHERE applicant_id = $1 AND purpose = $2",
        )
        .bind(applicant_id)
        .bind(purpose)
        .execute(&mut *conn)
        .await?;
        Ok(false)
    }
}

/// Emails a code. Best-effort, like every other email here.
async fn send_code(
    state: &AppState,
    tenant: &Tenant,
    to: &str,
    name: &str,
    purpose: &str,
    code: &str,
) {
    let organization = &tenant.record.name;
    let minutes = CODE_TTL.as_secs() / 60;
    let (subject, what) = if purpose == "verify" {
        (
            format!("{code} is your {organization} verification code"),
            "confirm your email address for the admission portal",
        )
    } else {
        (
            format!("{code} is your {organization} password reset code"),
            "choose a new password for the admission portal",
        )
    };
    let email = Email {
        to: to.to_owned(),
        subject,
        text: format!(
            "Hello {name},\n\nUse this code to {what}:\n\n    {code}\n\n\
             It expires in {minutes} minutes. If you didn't ask for it, you can ignore this email.\n\n\
             {organization} Admissions\n"
        ),
    };
    let from = crate::mail_sender::sending_address(
        &state.control,
        tenant.record.context.tenant_id.as_uuid(),
    )
    .await;
    if let Err(err) = state.mailer.send_as(email, from.as_deref()).await {
        tracing::warn!(error = %err, purpose, "sending an applicant code failed");
    }
}

#[derive(Deserialize, ToSchema)]
pub struct SignupBody {
    #[schema(example = "Ayesha Malik")]
    pub display_name: String,
    /// Required unless `use_fake_email`.
    #[serde(default)]
    pub email: String,
    /// 12–128 characters. Required unless `use_fake_email`, which generates one.
    #[serde(default)]
    pub password: String,
    /// Development only: make up a fake inbox and use its address and
    /// generated password for this account too.
    #[serde(default)]
    pub use_fake_email: bool,
}

/// Not `Debug`: may carry a generated password.
#[derive(Serialize, ToSchema)]
pub struct SignupResponse {
    pub applicant_id: Uuid,
    pub email: String,
    /// A 6-digit code has been emailed; verify before applying.
    pub verification_required: bool,
    /// The made-up inbox (address and password) when `use_fake_email` was
    /// set. Its password is also this account's password. Shown only here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fake_mailbox: Option<NewFakeMailbox>,
}

/// Creates an applicant account and emails a verification code.
#[utoipa::path(
    post,
    path = "/v1/applicant/signup",
    tag = "applicants",
    request_body = SignupBody,
    responses(
        (status = 201, description = "Created; verification code sent", body = SignupResponse),
        (status = 409, description = "An account with this email already exists", body = ProblemDetails),
        (status = 422, description = "Invalid name, email or password, or fake email unavailable", body = ProblemDetails),
        (status = 429, description = "Too many requests from this network", body = ProblemDetails)
    )
)]
async fn signup(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Json(body): Json<SignupBody>,
) -> Result<(StatusCode, Json<SignupResponse>), ApiError> {
    state.limits.applications.check(client_ip).await?;
    let display_name = body.display_name.trim().to_owned();
    if display_name.is_empty() || display_name.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Enter your name (up to 200 characters)".into(),
        ));
    }

    let (email, password, fake_mailbox) = if body.use_fake_email {
        let fake = state.fake_mail.as_ref().ok_or_else(|| {
            ApiError::Unprocessable(
                "Fake email isn't available here; sign up with your own email address".into(),
            )
        })?;
        let mut control = state.control.acquire().await?;
        let created = fake
            .create_mailbox(&mut control, &display_name, CreatedVia::Portal)
            .await
            .map_err(anyhow::Error::from)?;
        (
            created.address.clone(),
            created.password.clone(),
            Some(created),
        )
    } else {
        let email = normalise_email(&body.email)?;
        check_new_password(&body.password)?;
        (email, body.password, None)
    };
    let password_hash = hash_password(password).await?;

    let id = new_id();
    let mut tx = tenant.db.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO applicants (id, email, display_name, password_hash, uses_fake_email, token_epoch) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (email) DO NOTHING",
    )
    .bind(id)
    .bind(&email)
    .bind(&display_name)
    .bind(&password_hash)
    .bind(fake_mailbox.is_some())
    .bind(new_id())
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "An account with this email already exists. Sign in, or reset your password".into(),
        ));
    }
    let code = store_code(&mut tx, id, "verify").await?;
    tx.commit().await?;
    send_code(&state, &tenant, &email, &display_name, "verify", &code).await;

    Ok((
        StatusCode::CREATED,
        Json(SignupResponse {
            applicant_id: id,
            email,
            verification_required: true,
            fake_mailbox,
        }),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct VerifyBody {
    pub email: String,
    #[schema(example = "123456")]
    pub code: String,
}

/// Confirms the email address with the emailed code, and signs in.
#[utoipa::path(
    post,
    path = "/v1/applicant/verify",
    tag = "applicants",
    request_body = VerifyBody,
    responses(
        (status = 200, description = "Verified and signed in", body = ApplicantSessionResponse),
        (status = 422, description = "Wrong or expired code", body = ProblemDetails),
        (status = 429, description = "Too many requests from this network", body = ProblemDetails)
    )
)]
async fn verify(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Json(body): Json<VerifyBody>,
) -> Result<Json<ApplicantSessionResponse>, ApiError> {
    state.limits.login.check(client_ip).await?;
    let email = body.email.trim().to_ascii_lowercase();
    let mut tx = tenant.db.begin().await?;
    let row: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, token_epoch FROM applicants WHERE email = $1 FOR UPDATE")
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((id, epoch)) = row else {
        return Err(ApiError::Unprocessable(WRONG_CODE.into()));
    };
    if !consume_code(&mut tx, id, "verify", &body.code).await? {
        tx.commit().await?;
        return Err(ApiError::Unprocessable(WRONG_CODE.into()));
    }
    sqlx::query(
        "UPDATE applicants SET email_verified_at = coalesce(email_verified_at, now()), \
         last_sign_in_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let applicant = applicant_by_id(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("applicant vanished")))?;
    tx.commit().await?;
    Ok(Json(issue(&state, applicant, epoch)?))
}

#[derive(Deserialize, ToSchema)]
pub struct ResendCodeBody {
    pub email: String,
    /// `verify` (default) or `reset`.
    pub purpose: Option<String>,
}

/// Sends a new code. Always 202, so it never reveals which emails have
/// accounts; at most once a minute and five times per code.
#[utoipa::path(
    post,
    path = "/v1/applicant/resend-code",
    tag = "applicants",
    request_body = ResendCodeBody,
    responses(
        (status = 202, description = "Sent if there's something to send"),
        (status = 429, description = "Too many requests from this network", body = ProblemDetails)
    )
)]
async fn resend_code(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Json(body): Json<ResendCodeBody>,
) -> Result<StatusCode, ApiError> {
    state.limits.applications.check(client_ip).await?;
    let purpose = match body.purpose.as_deref() {
        None | Some("verify") => "verify",
        Some("reset") => "reset",
        Some(_) => {
            return Err(ApiError::Unprocessable(
                "purpose must be verify or reset".into(),
            ));
        }
    };
    let email = body.email.trim().to_ascii_lowercase();
    let mut tx = tenant.db.begin().await?;
    let row: Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT id, display_name, email_verified_at IS NOT NULL FROM applicants WHERE email = $1",
    )
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, name, verified)) = row else {
        return Ok(StatusCode::ACCEPTED);
    };
    if purpose == "verify" && verified {
        return Ok(StatusCode::ACCEPTED);
    }
    let throttled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM applicant_codes WHERE applicant_id = $1 AND purpose = $2 \
         AND (sent_at > now() - make_interval(secs => $3) OR send_count >= $4))",
    )
    .bind(id)
    .bind(purpose)
    .bind(MIN_RESEND_SECS as f64)
    .bind(MAX_CODE_SENDS)
    .fetch_one(&mut *tx)
    .await?;
    if throttled {
        return Ok(StatusCode::ACCEPTED);
    }
    let code = store_code(&mut tx, id, purpose).await?;
    tx.commit().await?;
    send_code(&state, &tenant, &email, &name, purpose, &code).await;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize, ToSchema)]
pub struct LoginBody {
    pub email: String,
    #[schema(format = Password)]
    pub password: String,
}

/// Signs an applicant in.
#[utoipa::path(
    post,
    path = "/v1/applicant/login",
    tag = "applicants",
    request_body = LoginBody,
    responses(
        (status = 200, description = "Signed in", body = ApplicantSessionResponse),
        (status = 401, description = "Wrong email or password", body = ProblemDetails),
        (status = 403, description = "Email not verified yet", body = ProblemDetails),
        (status = 429, description = "Too many attempts from this network", body = ProblemDetails)
    )
)]
async fn login(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Json(body): Json<LoginBody>,
) -> Result<Json<ApplicantSessionResponse>, ApiError> {
    state.limits.login.check(client_ip).await?;
    let email = body.email.trim().to_ascii_lowercase();
    let mut conn = tenant.db.acquire().await?;
    let row: Option<(Uuid, String, Uuid, bool)> = sqlx::query_as(
        "SELECT id, password_hash, token_epoch, email_verified_at IS NOT NULL \
         FROM applicants WHERE email = $1",
    )
    .bind(&email)
    .fetch_optional(&mut *conn)
    .await?;
    let hash = row.as_ref().map(|(_, hash, _, _)| hash.clone());
    let password = body.password;
    let matches = tokio::task::spawn_blocking(move || {
        mlms_auth::verify_password_or_dummy(&password, hash.as_deref())
    })
    .await
    .map_err(anyhow::Error::from)?;
    let Some((id, _, epoch, verified)) = row.filter(|_| matches) else {
        return Err(ApiError::Unauthorized);
    };
    if !verified {
        return Err(ApiError::Forbidden(
            "Verify your email address first: enter the code we sent you".into(),
        ));
    }
    sqlx::query("UPDATE applicants SET last_sign_in_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    let applicant = applicant_by_id(&mut conn, id)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    Ok(Json(issue(&state, applicant, epoch)?))
}

#[derive(Deserialize, ToSchema)]
pub struct ForgotBody {
    pub email: String,
}

/// Emails a password reset code. Always 202.
#[utoipa::path(
    post,
    path = "/v1/applicant/forgot-password",
    tag = "applicants",
    request_body = ForgotBody,
    responses(
        (status = 202, description = "Sent if the account exists"),
        (status = 429, description = "Too many requests from this network", body = ProblemDetails)
    )
)]
async fn forgot_password(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Json(body): Json<ForgotBody>,
) -> Result<StatusCode, ApiError> {
    resend_code(
        State(state),
        tenant,
        client_ip,
        Json(ResendCodeBody {
            email: body.email,
            purpose: Some("reset".into()),
        }),
    )
    .await
}

#[derive(Deserialize, ToSchema)]
pub struct ResetBody {
    pub email: String,
    pub code: String,
    #[schema(format = Password)]
    pub new_password: String,
}

/// Sets a new password with an emailed reset code. Ends every session, and
/// counts as verifying the email address (the code proves it).
#[utoipa::path(
    post,
    path = "/v1/applicant/reset-password",
    tag = "applicants",
    request_body = ResetBody,
    responses(
        (status = 204, description = "Password changed; sign in again"),
        (status = 422, description = "Wrong or expired code, or invalid password", body = ProblemDetails),
        (status = 429, description = "Too many requests from this network", body = ProblemDetails)
    )
)]
async fn reset_password(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Json(body): Json<ResetBody>,
) -> Result<StatusCode, ApiError> {
    state.limits.login.check(client_ip).await?;
    check_new_password(&body.new_password)?;
    let email = body.email.trim().to_ascii_lowercase();
    let password_hash = hash_password(body.new_password).await?;
    let mut tx = tenant.db.begin().await?;
    let id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM applicants WHERE email = $1 FOR UPDATE")
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(id) = id else {
        return Err(ApiError::Unprocessable(WRONG_CODE.into()));
    };
    if !consume_code(&mut tx, id, "reset", &body.code).await? {
        tx.commit().await?;
        return Err(ApiError::Unprocessable(WRONG_CODE.into()));
    }
    sqlx::query(
        "UPDATE applicants SET password_hash = $2, token_epoch = $3, \
         email_verified_at = coalesce(email_verified_at, now()) WHERE id = $1",
    )
    .bind(id)
    .bind(&password_hash)
    .bind(new_id())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The signed-in applicant.
#[utoipa::path(
    get,
    path = "/v1/applicant/me",
    tag = "applicants",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The applicant", body = Applicant),
        (status = 401, description = "Not signed in", body = ProblemDetails)
    )
)]
async fn me(session: ApplicantSession) -> Json<Applicant> {
    Json(session.applicant)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MyApplication {
    pub id: Uuid,
    pub program_id: Uuid,
    pub program_name: String,
    /// `submitted`, `under_review`, `accepted`, `rejected` or `withdrawn`.
    pub status: String,
    pub first_name: String,
    pub last_name: String,
    pub submitted_at: String,
    pub decided_at: Option<String>,
    pub withdrawn_at: Option<String>,
    pub entrance_test_date: Option<String>,
    pub entrance_test_starts_at: Option<String>,
    pub entrance_test_ends_at: Option<String>,
    pub entrance_test_room: Option<String>,
    /// What the admissions team wrote when deciding, if anything.
    pub review_notes: Option<String>,
    /// Once accepted: the new student's LMS address, which is also their
    /// sign-in. The temporary password went to the applicant's email.
    pub lms_email: Option<String>,
}

const MY_APPLICATION_SELECT: &str = "SELECT a.id, a.program_id, p.name AS program_name, \
    a.status, a.first_name, a.last_name, to_json(a.submitted_at) #>> '{}' AS submitted_at, \
    to_json(a.decided_at) #>> '{}' AS decided_at, to_json(a.withdrawn_at) #>> '{}' AS withdrawn_at, \
    to_char(a.entrance_test_date, 'YYYY-MM-DD') AS entrance_test_date, \
    to_char(a.entrance_test_starts_at, 'HH24:MI') AS entrance_test_starts_at, \
    to_char(a.entrance_test_ends_at, 'HH24:MI') AS entrance_test_ends_at, \
    a.entrance_test_room, \
    CASE WHEN a.status IN ('accepted', 'rejected') THEN a.review_notes END AS review_notes, \
    CASE WHEN a.status = 'accepted' THEN su.email END AS lms_email \
    FROM applications a JOIN programs p ON p.id = a.program_id \
    LEFT JOIN users su ON su.id = a.student_user_id";

/// The signed-in applicant's own applications, newest first.
#[utoipa::path(
    get,
    path = "/v1/applicant/applications",
    tag = "applicants",
    security(("bearer" = [])),
    responses((status = 200, description = "Applications", body = [MyApplication]))
)]
async fn my_applications(session: ApplicantSession) -> Result<Json<Vec<MyApplication>>, ApiError> {
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{MY_APPLICATION_SELECT} WHERE a.applicant_id = $1 ORDER BY a.submitted_at DESC"
        )))
        .bind(session.applicant.id)
        .fetch_all(&session.tenant.db)
        .await?,
    ))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Answer {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MyDocument {
    pub id: Uuid,
    pub file_name: String,
    pub file_size: i64,
    pub uploaded_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MyApplicationDetail {
    #[serde(flatten)]
    pub application: MyApplication,
    pub date_of_birth: Option<String>,
    pub phone: Option<String>,
    pub guardian_name: Option<String>,
    pub guardian_email: Option<String>,
    pub guardian_phone: Option<String>,
    pub answers: Vec<Answer>,
    pub documents: Vec<MyDocument>,
}

async fn my_application_detail(
    conn: &mut PgConnection,
    applicant_id: Uuid,
    id: Uuid,
) -> Result<MyApplicationDetail, ApiError> {
    let application: MyApplication = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{MY_APPLICATION_SELECT} WHERE a.id = $1 AND a.applicant_id = $2"
    )))
    .bind(id)
    .bind(applicant_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such application".into()))?;
    #[derive(sqlx::FromRow)]
    struct Personal {
        date_of_birth: Option<String>,
        phone: Option<String>,
        guardian_name: Option<String>,
        guardian_email: Option<String>,
        guardian_phone: Option<String>,
    }
    let personal: Personal = sqlx::query_as(
        "SELECT to_char(date_of_birth, 'YYYY-MM-DD') AS date_of_birth, phone, guardian_name, \
             guardian_email, guardian_phone FROM applications WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    let answers = sqlx::query_as(
        "SELECT label, value FROM application_answers WHERE application_id = $1 ORDER BY position",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let documents = sqlx::query_as(
        "SELECT id, file_name, file_size, to_json(uploaded_at) #>> '{}' AS uploaded_at \
         FROM application_documents WHERE application_id = $1 ORDER BY uploaded_at",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(MyApplicationDetail {
        application,
        date_of_birth: personal.date_of_birth,
        phone: personal.phone,
        guardian_name: personal.guardian_name,
        guardian_email: personal.guardian_email,
        guardian_phone: personal.guardian_phone,
        answers,
        documents,
    })
}

/// One of the signed-in applicant's own applications.
#[utoipa::path(
    get,
    path = "/v1/applicant/applications/{id}",
    tag = "applicants",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 200, description = "Application", body = MyApplicationDetail),
        (status = 404, description = "Not one of yours", body = ProblemDetails)
    )
)]
async fn my_application(
    session: ApplicantSession,
    Path(id): Path<Uuid>,
) -> Result<Json<MyApplicationDetail>, ApiError> {
    let mut conn = session.tenant.db.acquire().await?;
    Ok(Json(
        my_application_detail(&mut conn, session.applicant.id, id).await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AnswerInput {
    pub field_id: Uuid,
    pub value: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ApplyBody {
    pub program_id: Uuid,
    pub first_name: String,
    pub last_name: String,
    /// `YYYY-MM-DD`.
    pub date_of_birth: Option<String>,
    pub phone: Option<String>,
    pub guardian_name: Option<String>,
    pub guardian_email: Option<String>,
    pub guardian_phone: Option<String>,
    /// Answers to the portal's own questions for this program.
    #[serde(default)]
    pub answers: Vec<AnswerInput>,
}

/// Validates answers against the questions that apply to `program_id`,
/// returning (field, value) in the form's order. Required questions must be
/// answered; a required checkbox must be ticked.
pub fn validate_answers(
    fields: &[FormField],
    program_id: Uuid,
    answers: &[AnswerInput],
) -> Result<Vec<(FormField, String)>, ApiError> {
    let applicable: Vec<&FormField> = fields
        .iter()
        .filter(|f| f.program_id.is_none_or(|p| p == program_id))
        .collect();
    for answer in answers {
        if !applicable.iter().any(|f| f.id == answer.field_id) {
            return Err(ApiError::Unprocessable(
                "An answer is for a question this program doesn't ask".into(),
            ));
        }
    }
    let mut out = Vec::new();
    for field in applicable {
        let given = answers
            .iter()
            .find(|a| a.field_id == field.id)
            .map(|a| a.value.trim().to_owned())
            .filter(|v| !v.is_empty());
        let label = &field.label;
        let value = match (field.field_type.as_str(), given) {
            ("checkbox", given) => {
                let ticked = matches!(given.as_deref(), Some("true" | "yes" | "on" | "1"));
                if field.required && !ticked {
                    return Err(ApiError::Unprocessable(format!(
                        "{label}: this must be ticked"
                    )));
                }
                Some(if ticked { "Yes" } else { "No" }.to_owned())
            }
            (_, None) if field.required => {
                return Err(ApiError::Unprocessable(format!(
                    "{label}: an answer is required"
                )));
            }
            (_, None) => None,
            (kind, Some(value)) => {
                let limit = if kind == "textarea" { 5000 } else { 500 };
                if value.chars().count() > limit {
                    return Err(ApiError::Unprocessable(format!(
                        "{label}: at most {limit} characters"
                    )));
                }
                match kind {
                    "number" if value.parse::<f64>().is_err() => {
                        return Err(ApiError::Unprocessable(format!(
                            "{label}: must be a number"
                        )));
                    }
                    "date" if !is_calendar_date(&value) => {
                        return Err(ApiError::Unprocessable(format!("{label}: use YYYY-MM-DD")));
                    }
                    "select"
                        if !field
                            .options
                            .as_deref()
                            .unwrap_or_default()
                            .contains(&value) =>
                    {
                        return Err(ApiError::Unprocessable(format!(
                            "{label}: choose one of the options"
                        )));
                    }
                    _ => {}
                }
                Some(value)
            }
        };
        if let Some(value) = value {
            out.push((field.clone(), value));
        }
    }
    Ok(out)
}

/// Applies to a program. The portal must be open, and an applicant can't
/// have two live applications to the same program.
#[utoipa::path(
    post,
    path = "/v1/applicant/applications",
    tag = "applicants",
    security(("bearer" = [])),
    request_body = ApplyBody,
    responses(
        (status = 201, description = "Submitted", body = MyApplicationDetail),
        (status = 403, description = "Admissions are closed", body = ProblemDetails),
        (status = 409, description = "Already applied to this program", body = ProblemDetails),
        (status = 422, description = "Invalid details or answers", body = ProblemDetails)
    )
)]
async fn apply(
    State(state): State<AppState>,
    session: ApplicantSession,
    client_ip: ClientIp,
    Json(body): Json<ApplyBody>,
) -> Result<(StatusCode, Json<MyApplicationDetail>), ApiError> {
    state.limits.applications.check(client_ip).await?;
    let first_name = normalise_applicant_name(&body.first_name, "first_name")?;
    let last_name = normalise_applicant_name(&body.last_name, "last_name")?;
    let date_of_birth = match body.date_of_birth.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(date) if is_calendar_date(date) => Some(date.to_owned()),
        Some(_) => {
            return Err(ApiError::Unprocessable(
                "Dates of birth use YYYY-MM-DD".into(),
            ));
        }
    };
    let phone = normalise_phone(body.phone.as_deref())?;
    let guardian_name = body
        .guardian_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| normalise_applicant_name(name, "guardian_name"))
        .transpose()?;
    let guardian_email = body
        .guardian_email
        .as_deref()
        .filter(|email| !email.trim().is_empty())
        .map(normalise_email)
        .transpose()?;
    let guardian_phone = normalise_phone(body.guardian_phone.as_deref())?;

    let tenant = &session.tenant;
    let mut tx = tenant.db.begin().await?;
    if !portal::accepting_applications(&mut tx).await? {
        return Err(ApiError::Forbidden(
            "Admissions aren't open at the moment".into(),
        ));
    }
    let program_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM programs WHERE id = $1)")
            .bind(body.program_id)
            .fetch_one(&mut *tx)
            .await?;
    if !program_exists {
        return Err(ApiError::Unprocessable("No such program".into()));
    }
    // One live application per program; serialised on the applicant row.
    sqlx::query("SELECT 1 FROM applicants WHERE id = $1 FOR UPDATE")
        .bind(session.applicant.id)
        .execute(&mut *tx)
        .await?;
    let already: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM applications WHERE applicant_id = $1 AND program_id = $2 \
         AND status IN ('submitted', 'under_review', 'accepted'))",
    )
    .bind(session.applicant.id)
    .bind(body.program_id)
    .fetch_one(&mut *tx)
    .await?;
    if already {
        return Err(ApiError::Conflict(
            "You already have an application for this program".into(),
        ));
    }
    let fields = portal::form_fields(&mut tx).await?;
    let answers = validate_answers(&fields, body.program_id, &body.answers)?;

    let id = new_id();
    sqlx::query(
        "INSERT INTO applications \
             (id, program_id, first_name, last_name, date_of_birth, email, phone, \
              guardian_name, guardian_email, guardian_phone, applicant_id) \
         VALUES ($1, $2, $3, $4, $5::date, $6, $7, $8, $9, $10, $11)",
    )
    .bind(id)
    .bind(body.program_id)
    .bind(&first_name)
    .bind(&last_name)
    .bind(&date_of_birth)
    .bind(&session.applicant.email)
    .bind(&phone)
    .bind(&guardian_name)
    .bind(&guardian_email)
    .bind(&guardian_phone)
    .bind(session.applicant.id)
    .execute(&mut *tx)
    .await?;
    for (position, (field, value)) in answers.iter().enumerate() {
        sqlx::query(
            "INSERT INTO application_answers (id, application_id, field_id, label, value, position) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(new_id())
        .bind(id)
        .bind(field.id)
        .bind(&field.label)
        .bind(value)
        .bind(position as i32)
        .execute(&mut *tx)
        .await?;
    }
    let detail = my_application_detail(&mut tx, session.applicant.id, id).await?;
    tx.commit().await?;

    admission_mail::send_for_application(&state, tenant, id, "application_received", &[]).await;
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Withdraws one of the applicant's own applications, while it's still
/// waiting for a decision.
#[utoipa::path(
    post,
    path = "/v1/applicant/applications/{id}/withdraw",
    tag = "applicants",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 200, description = "Withdrawn", body = MyApplicationDetail),
        (status = 404, description = "Not one of yours", body = ProblemDetails),
        (status = 422, description = "Already decided or withdrawn", body = ProblemDetails)
    )
)]
async fn withdraw(
    session: ApplicantSession,
    Path(id): Path<Uuid>,
) -> Result<Json<MyApplicationDetail>, ApiError> {
    let mut tx = session.tenant.db.begin().await?;
    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM applications WHERE id = $1 AND applicant_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(session.applicant.id)
    .fetch_optional(&mut *tx)
    .await?;
    let status = status.ok_or_else(|| ApiError::NotFound("No such application".into()))?;
    if !matches!(status.as_str(), "submitted" | "under_review") {
        return Err(ApiError::Unprocessable(
            "Only an application still waiting for a decision can be withdrawn".into(),
        ));
    }
    sqlx::query("UPDATE applications SET status = 'withdrawn', withdrawn_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let detail = my_application_detail(&mut tx, session.applicant.id, id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

/// A presigned upload URL for a document on one of the applicant's own
/// applications, while it's still waiting for a decision.
#[utoipa::path(
    post,
    path = "/v1/applicant/applications/{id}/documents",
    tag = "applicants",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Application id")),
    request_body = RequestDocumentUploadBody,
    responses(
        (status = 201, description = "Upload URL", body = DocumentUpload),
        (status = 404, description = "Not one of yours", body = ProblemDetails),
        (status = 422, description = "Invalid file, or already decided", body = ProblemDetails)
    )
)]
async fn upload_document(
    State(state): State<AppState>,
    session: ApplicantSession,
    client_ip: ClientIp,
    Path(id): Path<Uuid>,
    Json(body): Json<RequestDocumentUploadBody>,
) -> Result<(StatusCode, Json<DocumentUpload>), ApiError> {
    state.limits.applications.check(client_ip).await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM applications WHERE id = $1 AND applicant_id = $2")
            .bind(id)
            .bind(session.applicant.id)
            .fetch_optional(&session.tenant.db)
            .await?;
    let status = status.ok_or_else(|| ApiError::NotFound("No such application".into()))?;
    if !matches!(status.as_str(), "submitted" | "under_review") {
        return Err(ApiError::Unprocessable(
            "Documents can only be added while the application is waiting for a decision".into(),
        ));
    }
    let upload = presign_document(&state, &session.tenant, id, &body).await?;
    Ok((StatusCode::CREATED, Json(upload)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(label: &str, kind: &str, required: bool, program: Option<Uuid>) -> FormField {
        FormField {
            id: Uuid::now_v7(),
            label: label.into(),
            help_text: None,
            field_type: kind.into(),
            options: (kind == "select").then(|| vec!["A".into(), "B".into()]),
            required,
            program_id: program,
            position: 0,
        }
    }

    fn answer(field: &FormField, value: &str) -> AnswerInput {
        AnswerInput {
            field_id: field.id,
            value: value.into(),
        }
    }

    #[test]
    fn answers_follow_their_questions() {
        let program = Uuid::now_v7();
        let other = Uuid::now_v7();
        let motivation = field("Why us?", "textarea", true, None);
        let score = field("Matric marks", "number", false, Some(program));
        let other_only = field("Portfolio link", "text", true, Some(other));
        let agree = field("I agree", "checkbox", true, None);
        let stream = field("Stream", "select", false, None);
        let fields = vec![
            motivation.clone(),
            score.clone(),
            other_only.clone(),
            agree.clone(),
            stream.clone(),
        ];

        let ok = validate_answers(
            &fields,
            program,
            &[
                answer(&motivation, " Physics "),
                answer(&agree, "true"),
                answer(&score, "910"),
            ],
        )
        .expect("valid");
        let values: Vec<(&str, &str)> = ok
            .iter()
            .map(|(f, v)| (f.label.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            values,
            vec![
                ("Why us?", "Physics"),
                ("Matric marks", "910"),
                ("I agree", "Yes")
            ]
        );

        for bad in [
            vec![answer(&agree, "true")],
            vec![answer(&motivation, "x")],
            vec![answer(&motivation, "x"), answer(&agree, "false")],
            vec![
                answer(&motivation, "x"),
                answer(&agree, "true"),
                answer(&score, "lots"),
            ],
            vec![
                answer(&motivation, "x"),
                answer(&agree, "true"),
                answer(&stream, "C"),
            ],
            vec![
                answer(&motivation, "x"),
                answer(&agree, "true"),
                answer(&other_only, "y"),
            ],
        ] {
            assert!(validate_answers(&fields, program, &bad).is_err());
        }
    }

    #[test]
    fn codes_are_six_digits_and_hashed_per_applicant() {
        for _ in 0..50 {
            let code = new_code();
            assert_eq!(code.len(), 6);
            assert!(code.bytes().all(|b| b.is_ascii_digit()));
        }
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        assert_eq!(code_hash(a, "123456"), code_hash(a, " 123456 "));
        assert_ne!(code_hash(a, "123456"), code_hash(b, "123456"));
    }

    #[test]
    fn applicant_tokens_never_verify_as_lms_tokens() {
        let secret = "a-test-secret-that-is-at-least-32-bytes-long";
        let lms = mlms_auth::PlatformTokenKeys::new(secret.as_bytes(), SESSION_TTL);
        let (token, _) = token_keys(secret)
            .issue(Uuid::now_v7(), Uuid::now_v7())
            .expect("issue");
        assert!(lms.verify(&token).is_err());
        assert!(token_keys(secret).verify(&token).is_ok());
    }
}
