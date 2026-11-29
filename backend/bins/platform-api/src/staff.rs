//! Platform staff accounts (PLAN.md §6). `admin` accounts can invite or
//! suspend another and manage organisations; `support` accounts can only
//! read the console.

use axum::Json;
use axum::extract::{Path, State};
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::signup::is_plausible_email;
use crate::staff_auth::PlatformAccess;

const TEMPORARY_PASSWORD_LEN: usize = 16;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(create_staff))
        .routes(routes!(list_staff))
        .routes(routes!(set_status))
}

pub(crate) fn temporary_password() -> String {
    mlms_secrets::generate_password(TEMPORARY_PASSWORD_LEN)
}

/// Argon2 is deliberately expensive; keep it off the async executor.
pub(crate) async fn hash_password(password: String) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || mlms_auth::hash_password(&password))
        .await
        .map_err(anyhow::Error::from)?
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("hashing a password: {err:?}")))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateStaffRequest {
    #[schema(example = "reviewer@modernlms.app")]
    pub email: String,
    pub display_name: String,
    /// `admin` or `support`.
    #[schema(example = "support")]
    pub role: String,
}

/// Not `Debug`: contains a temporary password.
#[derive(Serialize, ToSchema)]
pub struct CreatedStaff {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
    /// Shown once; the account must change it at first sign-in.
    pub temporary_password: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct StaffSummary {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    /// `admin` or `support`.
    pub role: String,
    /// `active` or `suspended`.
    pub status: String,
    /// RFC 3339.
    pub created_at: String,
}

fn parse_role(role: &str) -> Result<&str, ApiError> {
    match role {
        "admin" | "support" => Ok(role),
        _ => Err(ApiError::Unprocessable(
            "role must be admin or support".into(),
        )),
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetStatusRequest {
    /// `active` or `suspended`.
    #[schema(example = "suspended")]
    pub status: String,
}

/// Invites another platform staff member. They sign in with the returned
/// temporary password and are asked to change it immediately.
#[utoipa::path(
    post,
    path = "/v1/platform/staff",
    tag = "platform",
    security(("bearer" = [])),
    request_body = CreateStaffRequest,
    responses(
        (status = 201, description = "Staff account created", body = CreatedStaff),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Not an admin account, or signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 409, description = "Email already in use", body = ProblemDetails),
        (status = 422, description = "Invalid email, role or empty name", body = ProblemDetails)
    )
)]
async fn create_staff(
    State(state): State<AppState>,
    access: PlatformAccess,
    Json(request): Json<CreateStaffRequest>,
) -> Result<(axum::http::StatusCode, Json<CreatedStaff>), ApiError> {
    access.staff.require_admin()?;
    let email = request.email.trim().to_ascii_lowercase();
    if !is_plausible_email(&email) {
        return Err(ApiError::Unprocessable("Not a valid email address".into()));
    }
    let display_name = request.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "display_name must be 1-200 characters".into(),
        ));
    }
    let role = parse_role(&request.role)?;

    let temporary_password = temporary_password();
    let password_hash = hash_password(temporary_password.clone()).await?;
    let id = new_id();

    let mut tx = state.pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO platform_staff (id, email, display_name, password_hash, role, must_change_password) \
         VALUES ($1, $2, $3, $4, $5, true) ON CONFLICT (email) DO NOTHING",
    )
    .bind(id)
    .bind(&email)
    .bind(display_name)
    .bind(password_hash)
    .bind(role)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "A staff account with that email already exists".into(),
        ));
    }
    audit::record(
        &mut tx,
        access.staff.staff_id,
        "platform_staff.created",
        "platform_staff",
        &id.to_string(),
        serde_json::json!({ "email": email, "role": role }),
    )
    .await?;
    tx.commit().await?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(CreatedStaff {
            id,
            email,
            display_name: display_name.to_owned(),
            role: role.to_owned(),
            temporary_password,
        }),
    ))
}

/// Platform staff accounts, newest first.
#[utoipa::path(
    get,
    path = "/v1/platform/staff",
    tag = "platform",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Staff accounts", body = [StaffSummary]),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails)
    )
)]
async fn list_staff(
    State(state): State<AppState>,
    _access: PlatformAccess,
) -> Result<Json<Vec<StaffSummary>>, ApiError> {
    let staff: Vec<StaffSummary> = sqlx::query_as(
        "SELECT id, email, display_name, role, status, to_json(created_at) #>> '{}' AS created_at \
         FROM platform_staff ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(staff))
}

/// Suspends or reactivates a colleague's account. A suspension ends their
/// live sessions immediately; an account can't suspend itself, which also
/// keeps the platform from ever losing its last active staff account.
#[utoipa::path(
    patch,
    path = "/v1/platform/staff/{id}",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Staff account id")),
    request_body = SetStatusRequest,
    responses(
        (status = 204, description = "Status updated"),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Not an admin account, or signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such staff account", body = ProblemDetails),
        (status = 409, description = "Would suspend your own account", body = ProblemDetails),
        (status = 422, description = "status must be active or suspended", body = ProblemDetails)
    )
)]
async fn set_status(
    State(state): State<AppState>,
    access: PlatformAccess,
    Path(id): Path<Uuid>,
    Json(request): Json<SetStatusRequest>,
) -> Result<axum::http::StatusCode, ApiError> {
    access.staff.require_admin()?;
    if request.status != "active" && request.status != "suspended" {
        return Err(ApiError::Unprocessable(
            "status must be active or suspended".into(),
        ));
    }
    if request.status == "suspended" && id == access.staff.staff_id {
        return Err(ApiError::Conflict(
            "You can't suspend your own account".into(),
        ));
    }

    let mut tx = state.pool.begin().await?;
    let current: Option<String> =
        sqlx::query_scalar("SELECT status FROM platform_staff WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(current) = current else {
        return Err(ApiError::NotFound("No such staff account".into()));
    };
    if current == request.status {
        tx.commit().await?;
        return Ok(axum::http::StatusCode::NO_CONTENT);
    }

    // The caller is always active and is never the target (blocked above), so
    // the platform can never be left with zero active staff through this
    // endpoint.
    sqlx::query("UPDATE platform_staff SET status = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&request.status)
        .execute(&mut *tx)
        .await?;
    if request.status == "suspended" {
        crate::staff_auth::revoke_all(&mut tx, id, "suspended", None).await?;
    }
    audit::record(
        &mut tx,
        access.staff.staff_id,
        if request.status == "suspended" {
            "platform_staff.suspended"
        } else {
            "platform_staff.reactivated"
        },
        "platform_staff",
        &id.to_string(),
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
