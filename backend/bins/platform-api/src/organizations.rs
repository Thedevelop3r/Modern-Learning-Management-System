//! Tenant list, detail and lifecycle for the platform console: tenant
//! list, status, resource usage, suspend/resume, and impersonation with
//! consent and audit.
//!
//! Usage metering (`organization_usage`) reads a handful of counts directly
//! from the tenant's own database rather than a precomputed rollup, since
//! none exists: active students and staff, bytes summed across every table
//! that records an uploaded file's size, live sessions scheduled this month,
//! and observed live participation minutes. It is display only: the
//! product has no plans or limits, so there is nothing to enforce.
//!
//! "Consent" here means every impersonation is written to the
//! organisation's own audit log (visible to its admins), not that the
//! impersonated user is asked in the moment — there's no such flow
//! anywhere in the product yet.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_auth::RefreshToken;
use mlms_core::TenantId;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::staff_auth::{PlatformAccess, PlatformStaff};

const DEFAULT_PAGE: i64 = 50;
const MAX_PAGE: i64 = 200;
const RECENT_JOBS: i64 = 10;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_organizations))
        .routes(routes!(get_organization))
        .routes(routes!(organization_usage))
        .routes(routes!(suspend_organization))
        .routes(routes!(reactivate_organization))
        .routes(routes!(impersonate))
        .routes(routes!(list_support_notes, add_support_note))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ListQuery {
    /// Filter by status: `pending_verification`, `provisioning`, `active`,
    /// `suspended` or `failed`.
    pub status: Option<String>,
    /// Case-insensitive match against the organisation's name or slug
    /// (support tooling: quickly finding an organisation to look at or act
    /// on, PLAN.md §6's own "support tooling").
    pub q: Option<String>,
    /// Entries per page (1-200, default 50).
    pub limit: Option<i64>,
    /// Return organisations older than this one (from the previous page).
    pub before: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct OrganizationSummary {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub country_code: String,
    /// `pending_verification`, `provisioning`, `active`, `suspended` or `failed`.
    pub status: String,
    /// Where its resources were allocated; `null` before provisioning.
    pub region: Option<String>,
    /// RFC 3339.
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DomainSummary {
    pub hostname: String,
    pub is_primary: bool,
    /// `pending_verification`, `verified`, `active` or `misconfigured`.
    pub status: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ProvisioningJobSummary {
    pub id: Uuid,
    /// `pending`, `running`, `succeeded` or `failed`.
    pub status: String,
    pub attempts: i32,
    pub last_error: Option<String>,
    /// RFC 3339.
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrganizationDetail {
    #[serde(flatten)]
    pub summary: OrganizationSummary,
    pub timezone: String,
    pub default_locale: String,
    /// The allocated database host and bucket; never the database password.
    pub database_host: Option<String>,
    pub database_name: Option<String>,
    pub bucket: Option<String>,
    pub domains: Vec<DomainSummary>,
    /// Most recent provisioning attempts, newest first.
    pub recent_provisioning_jobs: Vec<ProvisioningJobSummary>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SuspendRequest {
    /// Shown to nobody but recorded in the audit log.
    pub reason: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrganizationUsage {
    /// `students` rows with `status = 'active'`.
    pub student_count: i64,
    /// Distinct active users holding any role other than `student` or
    /// `guardian`.
    pub staff_count: i64,
    /// Bytes summed across `lessons`, `assignment_submissions`,
    /// `quiz_answers` and `application_documents` -- every table that
    /// records an uploaded file's size. Not exhaustive of every byte
    /// actually stored (some upload paths don't record a size), but
    /// exhaustive of every one that does.
    pub storage_bytes: i64,
    /// `live_sessions` whose `starts_at` falls in the current calendar
    /// month -- a count, not a duration; kept alongside
    /// [`OrganizationUsage::live_minutes_this_month`] since it's a cheap,
    /// already-existing signal for "how many classes ran", not a duplicate.
    pub live_sessions_this_month: i64,
    /// Real usage (`usage.rs`'s own `live_participation` table, PLAN.md
    /// §5): this calendar month's overlap with each participation interval.
    /// Unreported leaves are capped at four hours.
    pub live_minutes_this_month: i64,
}

/// Organisations, newest first.
#[utoipa::path(
    get,
    path = "/v1/platform/organizations",
    tag = "platform",
    security(("bearer" = [])),
    params(ListQuery),
    responses(
        (status = 200, description = "Organisations", body = [OrganizationSummary]),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails)
    )
)]
async fn list_organizations(
    State(state): State<AppState>,
    _access: PlatformAccess,
    Query(query): Query<ListQuery>,
) -> Result<Json<Vec<OrganizationSummary>>, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
    let like = query.q.as_ref().map(|q| format!("%{}%", q.trim()));
    let organizations: Vec<OrganizationSummary> = sqlx::query_as(
        "SELECT o.id, o.slug, o.name, o.kind, o.country_code, o.status, \
                r.region, to_json(o.created_at) #>> '{}' AS created_at \
         FROM organizations o LEFT JOIN tenant_resources r ON r.tenant_id = o.id \
         WHERE ($1::text IS NULL OR o.status = $1) \
           AND ($2::text IS NULL OR o.name ILIKE $2 OR o.slug ILIKE $2) \
           AND ($3::uuid IS NULL OR (o.created_at, o.id) < (SELECT created_at, id FROM organizations WHERE id = $3)) \
         ORDER BY o.created_at DESC, o.id DESC \
         LIMIT $4",
    )
    .bind(&query.status)
    .bind(&like)
    .bind(query.before)
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(organizations))
}

struct Detail {
    summary: OrganizationSummary,
    timezone: String,
    default_locale: String,
    database_host: Option<String>,
    database_name: Option<String>,
}

async fn load_summary(state: &AppState, id: Uuid) -> Result<Detail, ApiError> {
    type Row = (
        Uuid,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT o.id, o.slug, o.name, o.kind, o.country_code, o.status, \
                r.region, to_json(o.created_at) #>> '{}' AS created_at, \
                o.timezone, o.default_locale, r.database_host, r.database_name \
         FROM organizations o LEFT JOIN tenant_resources r ON r.tenant_id = o.id \
         WHERE o.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((
        id,
        slug,
        name,
        kind,
        country_code,
        status,
        region,
        created_at,
        timezone,
        default_locale,
        database_host,
        database_name,
    )) = row
    else {
        return Err(ApiError::NotFound("No such organisation".into()));
    };
    Ok(Detail {
        summary: OrganizationSummary {
            id,
            slug,
            name,
            kind,
            country_code,
            status,
            region,
            created_at,
        },
        timezone,
        default_locale,
        database_host,
        database_name,
    })
}

/// An organisation's structure, allocated resources, custom domains and
/// recent provisioning attempts.
#[utoipa::path(
    get,
    path = "/v1/platform/organizations/{id}",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Organisation id")),
    responses(
        (status = 200, description = "Organisation detail", body = OrganizationDetail),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such organisation", body = ProblemDetails)
    )
)]
async fn get_organization(
    State(state): State<AppState>,
    _access: PlatformAccess,
    Path(id): Path<Uuid>,
) -> Result<Json<OrganizationDetail>, ApiError> {
    let Detail {
        summary,
        timezone,
        default_locale,
        database_host,
        database_name,
    } = load_summary(&state, id).await?;
    let bucket: Option<String> =
        sqlx::query_scalar("SELECT bucket FROM tenant_resources WHERE tenant_id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;
    let domains: Vec<DomainSummary> = sqlx::query_as(
        "SELECT hostname, is_primary, status FROM domains WHERE tenant_id = $1 ORDER BY hostname",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let recent_provisioning_jobs: Vec<ProvisioningJobSummary> = sqlx::query_as(
        "SELECT id, status, attempts, last_error, to_json(created_at) #>> '{}' AS created_at \
         FROM provisioning_jobs WHERE tenant_id = $1 ORDER BY created_at DESC LIMIT $2",
    )
    .bind(id)
    .bind(RECENT_JOBS)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(OrganizationDetail {
        summary,
        timezone,
        default_locale,
        database_host,
        database_name,
        bucket,
        domains,
        recent_provisioning_jobs,
    }))
}

/// Current resource usage (PLAN.md §5's "Admins see usage"). See the
/// module doc comment for what each count means and doesn't.
#[utoipa::path(
    get,
    path = "/v1/platform/organizations/{id}/usage",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Organisation id")),
    responses(
        (status = 200, description = "Current resource usage", body = OrganizationUsage),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such organisation", body = ProblemDetails),
        (status = 409, description = "Organisation's resources aren't ready yet", body = ProblemDetails)
    )
)]
async fn organization_usage(
    State(state): State<AppState>,
    _access: PlatformAccess,
    Path(id): Path<Uuid>,
) -> Result<Json<OrganizationUsage>, ApiError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM organizations WHERE id = $1)")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
    if !exists {
        return Err(ApiError::NotFound("no such organisation".into()));
    }

    let tenant_db = state
        .registry
        .pool(TenantId::from_uuid(id))
        .await
        .map_err(|_| ApiError::Conflict("Organisation's resources aren't ready yet".into()))?;

    let student_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM students WHERE status = 'active'")
            .fetch_one(&tenant_db)
            .await?;
    let staff_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT ra.user_id) FROM role_assignments ra \
         JOIN users u ON u.id = ra.user_id \
         WHERE u.status = 'active' AND ra.role NOT IN ('student', 'guardian')",
    )
    .fetch_one(&tenant_db)
    .await?;
    let storage_bytes: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(size), 0)::bigint FROM ( \
             SELECT file_size AS size FROM lessons WHERE file_size IS NOT NULL \
             UNION ALL SELECT file_size FROM assignment_submissions WHERE file_size IS NOT NULL \
             UNION ALL SELECT file_size FROM quiz_answers WHERE file_size IS NOT NULL \
             UNION ALL SELECT file_size FROM application_documents \
         ) AS sizes",
    )
    .fetch_one(&tenant_db)
    .await?;
    let live_sessions_this_month: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM live_sessions \
         WHERE date_trunc('month', starts_at) = date_trunc('month', now())",
    )
    .fetch_one(&tenant_db)
    .await?;
    let live_minutes_this_month: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(GREATEST( \
             EXTRACT(EPOCH FROM ( \
                 LEAST(COALESCE(left_at, LEAST(now(), joined_at + interval '4 hours')), now()) \
                 - GREATEST(joined_at, date_trunc('month', now())) \
             )) / 60, 0 \
         )), 0)::bigint FROM live_participation",
    )
    .fetch_one(&tenant_db)
    .await?;

    Ok(Json(OrganizationUsage {
        student_count,
        staff_count,
        storage_bytes,
        live_sessions_this_month,
        live_minutes_this_month,
    }))
}

async fn transition(
    state: &AppState,
    staff: &PlatformStaff,
    id: Uuid,
    from: &str,
    to: &str,
    action: &str,
    details: serde_json::Value,
) -> Result<StatusCode, ApiError> {
    staff.require_admin()?;
    let mut tx = state.pool.begin().await?;
    let slug: Option<String> = sqlx::query_scalar(
        "UPDATE organizations SET status = $2, updated_at = now() \
         WHERE id = $1 AND status = $3 RETURNING slug",
    )
    .bind(id)
    .bind(to)
    .bind(from)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(slug) = slug else {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM organizations WHERE id = $1)")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        return Err(if exists {
            ApiError::Conflict(format!("Organisation is not {from}"))
        } else {
            ApiError::NotFound("No such organisation".into())
        });
    };
    audit::record(
        &mut tx,
        staff.staff_id,
        action,
        "organization",
        &id.to_string(),
        details,
    )
    .await?;
    tx.commit().await?;
    if let Some(events) = &state.events {
        events.publish_status_changed(&slug).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Suspends an active organisation: its host stops resolving to a live
/// tenant and every account's session ends on its next request.
#[utoipa::path(
    post,
    path = "/v1/platform/organizations/{id}/suspend",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Organisation id")),
    request_body = SuspendRequest,
    responses(
        (status = 204, description = "Suspended"),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Not an admin account, or signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such organisation", body = ProblemDetails),
        (status = 409, description = "Organisation is not active", body = ProblemDetails)
    )
)]
async fn suspend_organization(
    State(state): State<AppState>,
    access: PlatformAccess,
    Path(id): Path<Uuid>,
    Json(request): Json<SuspendRequest>,
) -> Result<StatusCode, ApiError> {
    transition(
        &state,
        &access.staff,
        id,
        "active",
        "suspended",
        "organization.suspended",
        serde_json::json!({ "reason": request.reason }),
    )
    .await
}

/// Reactivates a suspended organisation.
#[utoipa::path(
    post,
    path = "/v1/platform/organizations/{id}/reactivate",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Organisation id")),
    responses(
        (status = 204, description = "Reactivated"),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Not an admin account, or signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such organisation", body = ProblemDetails),
        (status = 409, description = "Organisation is not suspended", body = ProblemDetails)
    )
)]
async fn reactivate_organization(
    State(state): State<AppState>,
    access: PlatformAccess,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    transition(
        &state,
        &access.staff,
        id,
        "suspended",
        "active",
        "organization.reactivated",
        serde_json::json!({}),
    )
    .await
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ImpersonateRequest {
    /// The user's id, or their email address.
    #[schema(example = "sara.khan@hps.edu.pk")]
    pub user: String,
    /// Not shown to the impersonated user, but recorded in both the
    /// platform and the organisation's own audit log.
    pub reason: String,
}

/// Not `Debug`: contains a token.
#[derive(Serialize, ToSchema)]
pub struct ImpersonationToken {
    pub access_token: String,
    #[schema(example = "Bearer")]
    pub token_type: String,
    pub expires_in: u64,
    pub user: ImpersonatedUser,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImpersonatedUser {
    pub id: Uuid,
    pub display_name: String,
    pub email: Option<String>,
    pub username: Option<String>,
}

/// Issues a short-lived access token signed in as one of the organisation's
/// users, for support. No refresh token is issued, so the session can't be
/// extended past its expiry; a session row is still created (with a refresh
/// hash whose plaintext is discarded) so the usual session checks apply and
/// it shows up in the user's own "signed-in devices" list.
#[utoipa::path(
    post,
    path = "/v1/platform/organizations/{id}/impersonate",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Organisation id")),
    request_body = ImpersonateRequest,
    responses(
        (status = 200, description = "A tenant access token for the user", body = ImpersonationToken),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Not an admin account, or signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such organisation, or no such user in it", body = ProblemDetails),
        (status = 409, description = "Organisation isn't active, its resources aren't ready, or the user is suspended", body = ProblemDetails),
        (status = 422, description = "reason must not be empty", body = ProblemDetails)
    )
)]
async fn impersonate(
    State(state): State<AppState>,
    access: PlatformAccess,
    Path(id): Path<Uuid>,
    Json(request): Json<ImpersonateRequest>,
) -> Result<Json<ImpersonationToken>, ApiError> {
    access.staff.require_admin()?;
    let reason = request.reason.trim();
    if reason.is_empty() {
        return Err(ApiError::Unprocessable("reason must not be empty".into()));
    }

    let org_status: Option<String> =
        sqlx::query_scalar("SELECT status FROM organizations WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;
    match org_status.as_deref() {
        None => return Err(ApiError::NotFound("No such organisation".into())),
        Some("active") => {}
        Some(_) => return Err(ApiError::Conflict("Organisation is not active".into())),
    }

    let tenant_db = state
        .registry
        .pool(TenantId::from_uuid(id))
        .await
        .map_err(|_| ApiError::Conflict("Organisation's resources aren't ready yet".into()))?;

    type UserRow = (Uuid, String, Option<String>, Option<String>, String);
    let identifier = request.user.trim();
    let user: Option<UserRow> = if let Ok(user_id) = Uuid::parse_str(identifier) {
        sqlx::query_as("SELECT id, display_name, email, username, status FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&tenant_db)
            .await?
    } else {
        sqlx::query_as(
            "SELECT id, display_name, email, username, status FROM users \
             WHERE lower(email) = $1",
        )
        .bind(identifier.to_ascii_lowercase())
        .fetch_optional(&tenant_db)
        .await?
    };
    let Some((user_id, display_name, email, username, status)) = user else {
        return Err(ApiError::NotFound(
            "No such user in this organisation".into(),
        ));
    };
    if status != "active" {
        return Err(ApiError::Conflict("That account is suspended".into()));
    }

    let staff_email: String = sqlx::query_scalar("SELECT email FROM platform_staff WHERE id = $1")
        .bind(access.staff.staff_id)
        .fetch_one(&state.pool)
        .await?;

    let session_id = mlms_core::new_id();
    let (access_token, claims) = state
        .tokens
        .issue(user_id, TenantId::from_uuid(id), session_id)
        .map_err(anyhow::Error::from)?;
    let expires_in = claims.exp - claims.iat;

    // Recorded on the platform side first: if this fails, no tenant session
    // is ever created, so a working impersonation is never left unaudited.
    let mut platform_tx = state.pool.begin().await?;
    audit::record(
        &mut platform_tx,
        access.staff.staff_id,
        "organization.impersonated",
        "organization",
        &id.to_string(),
        serde_json::json!({ "user_id": user_id, "reason": reason }),
    )
    .await?;
    platform_tx.commit().await?;

    // Recorded on the tenant side too, in the same transaction as the
    // session: visible to the organisation's own admins via its usual audit
    // log, and to the impersonated user via their own signed-in devices list.
    // The refresh token's plaintext is discarded, so this impersonation can never
    // be extended past the access token issued above.
    let unusable_refresh = RefreshToken::generate();
    let mut tenant_tx = tenant_db.begin().await?;
    sqlx::query(
        "INSERT INTO sessions (id, user_id, refresh_hash, expires_at, user_agent) \
         VALUES ($1, $2, $3, now() + make_interval(secs => $4), $5)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(unusable_refresh.hash())
    .bind(expires_in as f64)
    .bind(format!("Modern LMS platform support ({staff_email})"))
    .execute(&mut *tenant_tx)
    .await?;
    sqlx::query(
        "INSERT INTO audit_log (id, actor_user_id, action, target_type, target_id, details) \
         VALUES ($1, NULL, 'user.impersonated', 'user', $2, $3)",
    )
    .bind(mlms_core::new_id())
    .bind(user_id.to_string())
    .bind(serde_json::json!({ "staff_email": staff_email, "reason": reason }))
    .execute(&mut *tenant_tx)
    .await?;
    tenant_tx.commit().await?;

    Ok(Json(ImpersonationToken {
        access_token,
        token_type: "Bearer".to_owned(),
        expires_in,
        user: ImpersonatedUser {
            id: user_id,
            display_name,
            email,
            username,
        },
    }))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SupportNote {
    pub id: Uuid,
    pub staff_id: Option<Uuid>,
    pub staff_name: Option<String>,
    pub note: String,
    /// RFC 3339.
    pub created_at: String,
}

/// Internal notes platform staff have left on this organisation (support
/// tooling, PLAN.md §6), newest first. Visible only from the console --
/// nothing here is shown to the organisation itself.
#[utoipa::path(
    get,
    path = "/v1/platform/organizations/{id}/support-notes",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Organisation id")),
    responses(
        (status = 200, description = "Notes, newest first", body = [SupportNote]),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such organisation", body = ProblemDetails)
    )
)]
async fn list_support_notes(
    State(state): State<AppState>,
    _access: PlatformAccess,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<SupportNote>>, ApiError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM organizations WHERE id = $1)")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
    if !exists {
        return Err(ApiError::NotFound("No such organisation".into()));
    }
    let notes: Vec<SupportNote> = sqlx::query_as(
        "SELECT n.id, n.staff_id, p.display_name AS staff_name, n.note, \
                to_json(n.created_at) #>> '{}' AS created_at \
         FROM organization_support_notes n LEFT JOIN platform_staff p ON p.id = n.staff_id \
         WHERE n.organization_id = $1 ORDER BY n.created_at DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(notes))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddSupportNoteRequest {
    #[schema(min_length = 1, max_length = 4000)]
    pub note: String,
}

/// Leaves a new support note on this organisation. Both `admin` and
/// `support`-role staff can add one -- unlike suspending or impersonating, a
/// note changes nothing about the organisation itself.
#[utoipa::path(
    post,
    path = "/v1/platform/organizations/{id}/support-notes",
    tag = "platform",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Organisation id")),
    request_body = AddSupportNoteRequest,
    responses(
        (status = 201, description = "Added", body = SupportNote),
        (status = 401, description = "Missing or invalid token", body = ProblemDetails),
        (status = 403, description = "Signed in with a temporary password not yet changed", body = ProblemDetails),
        (status = 404, description = "No such organisation", body = ProblemDetails),
        (status = 422, description = "note must not be empty", body = ProblemDetails)
    )
)]
async fn add_support_note(
    State(state): State<AppState>,
    access: PlatformAccess,
    Path(id): Path<Uuid>,
    Json(request): Json<AddSupportNoteRequest>,
) -> Result<(StatusCode, Json<SupportNote>), ApiError> {
    let note = request.note.trim();
    if note.is_empty() {
        return Err(ApiError::Unprocessable("note must not be empty".into()));
    }
    let mut tx = state.pool.begin().await?;
    let note_id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO organization_support_notes (id, organization_id, staff_id, note) \
         SELECT $1, id, $2, $3 FROM organizations WHERE id = $4 RETURNING id",
    )
    .bind(mlms_core::new_id())
    .bind(access.staff.staff_id)
    .bind(note)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(note_id) = note_id else {
        return Err(ApiError::NotFound("No such organisation".into()));
    };
    audit::record(
        &mut tx,
        access.staff.staff_id,
        "organization.support_note_added",
        "organization",
        &id.to_string(),
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;

    let created: SupportNote = sqlx::query_as(
        "SELECT n.id, n.staff_id, p.display_name AS staff_name, n.note, \
                to_json(n.created_at) #>> '{}' AS created_at \
         FROM organization_support_notes n LEFT JOIN platform_staff p ON p.id = n.staff_id \
         WHERE n.id = $1",
    )
    .bind(note_id)
    .fetch_one(&state.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(created)))
}
