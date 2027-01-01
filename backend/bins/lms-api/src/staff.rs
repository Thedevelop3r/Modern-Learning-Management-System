//! Staff accounts (PLAN.md §6): generated IDs and usernames, temporary
//! passwords, placement in campuses and departments, and account status.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts::{self, Mode, Overrides, Person, Subject, Templates};
use crate::assignments::{self, AssignmentBody};
use crate::audit;
use crate::authz::{self, Access};
use crate::credentials::{self, Occasion, SendCredentialsQuery};
use crate::sessions::{self, RevokeReason};
use crate::students::csv_cell;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_staff, create_staff))
        .routes(routes!(export_staff))
        .routes(routes!(get_staff, update_staff))
        .routes(routes!(set_status))
        .routes(routes!(reset_password))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct StaffMember {
    pub user_id: Uuid,
    #[schema(example = "GHS-SCI-2026-0042")]
    pub staff_id: String,
    #[schema(example = "sara.khan")]
    pub username: Option<String>,
    pub email: String,
    pub display_name: String,
    pub first_name: String,
    pub last_name: String,
    pub job_title: Option<String>,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    /// `active` or `suspended`.
    pub status: String,
    /// Still using a temporary password.
    pub must_change_password: bool,
}

/// `SELECT` for [`StaffMember`] followed by the given clause.
macro_rules! staff_select {
    ($rest:literal) => {
        concat!(
            "SELECT s.user_id, s.staff_id, u.username, u.email, u.display_name, s.first_name, \
             s.last_name, s.job_title, s.campus_id, s.department_id, u.status, \
             u.must_change_password \
             FROM staff s JOIN users u ON u.id = s.user_id ",
            $rest
        )
    };
}

pub(crate) async fn fetch_member(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<StaffMember, ApiError> {
    sqlx::query_as(staff_select!("WHERE s.user_id = $1"))
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such staff member".into()))
}

pub(crate) fn member_resource(member: &StaffMember) -> Resource {
    Resource::unit(member.campus_id, member.department_id)
}

fn display_name(first_name: &str, last_name: &str) -> String {
    format!("{first_name} {last_name}").trim().to_owned()
}

fn normalise_job_title(job_title: Option<&str>) -> Result<Option<String>, ApiError> {
    let job_title = job_title.map(str::trim).filter(|title| !title.is_empty());
    if job_title.is_some_and(|title| title.chars().count() > 100) {
        return Err(ApiError::Unprocessable(
            "Job titles must be at most 100 characters".into(),
        ));
    }
    Ok(job_title.map(str::to_owned))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct StaffQuery {
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    /// `active` or `suspended`.
    pub status: Option<String>,
}

/// Staff the caller may view, ordered by staff ID.
#[utoipa::path(
    get,
    path = "/v1/staff",
    tag = "people",
    security(("bearer" = [])),
    params(StaffQuery),
    responses(
        (status = 200, description = "Staff", body = [StaffMember]),
        (status = 403, description = "Missing user.view", body = ProblemDetails)
    )
)]
async fn list_staff(
    access: Access,
    Query(query): Query<StaffQuery>,
) -> Result<Json<Vec<StaffMember>>, ApiError> {
    access.require_anywhere(keys::USER_VIEW)?;
    let rows: Vec<StaffMember> = sqlx::query_as(staff_select!(
        "WHERE ($1::uuid IS NULL OR s.campus_id = $1) \
           AND ($2::uuid IS NULL OR s.department_id = $2) \
           AND ($3::text IS NULL OR u.status = $3) \
         ORDER BY s.staff_id"
    ))
    .bind(query.campus_id)
    .bind(query.department_id)
    .bind(query.status)
    .fetch_all(access.db())
    .await?;
    // Scoped viewers see only staff inside their campuses and departments.
    Ok(Json(
        rows.into_iter()
            .filter(|member| access.allows(keys::USER_VIEW, &member_resource(member)))
            .collect(),
    ))
}

/// Exports visible staff matching the query filters as CSV.
#[utoipa::path(
    get,
    path = "/v1/staff/export",
    tag = "people",
    security(("bearer" = [])),
    params(StaffQuery),
    responses(
        (status = 200, description = "CSV file of matching staff", body = String, content_type = "text/csv"),
        (status = 403, description = "Missing user.view", body = ProblemDetails)
    )
)]
async fn export_staff(
    access: Access,
    Query(query): Query<StaffQuery>,
) -> Result<Response, ApiError> {
    access.require_anywhere(keys::USER_VIEW)?;
    let rows: Vec<StaffMember> = sqlx::query_as(staff_select!(
        "WHERE ($1::uuid IS NULL OR s.campus_id = $1) \
           AND ($2::uuid IS NULL OR s.department_id = $2) \
           AND ($3::text IS NULL OR u.status = $3) \
         ORDER BY s.staff_id"
    ))
    .bind(query.campus_id)
    .bind(query.department_id)
    .bind(query.status)
    .fetch_all(access.db())
    .await?;

    let mut csv =
        String::from("staff_id,first_name,last_name,username,email,job_title,status\r\n");
    for member in rows
        .into_iter()
        .filter(|member| access.allows(keys::USER_VIEW, &member_resource(member)))
    {
        let fields = [
            csv_cell(&member.staff_id),
            csv_cell(&member.first_name),
            csv_cell(&member.last_name),
            csv_cell(member.username.as_deref().unwrap_or("")),
            csv_cell(&member.email),
            csv_cell(member.job_title.as_deref().unwrap_or("")),
            csv_cell(&member.status),
        ];
        csv.push_str(&fields.join(","));
        csv.push_str("\r\n");
    }

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"staff.csv\"".to_owned(),
            ),
        ],
        csv,
    )
        .into_response())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateStaffBody {
    #[schema(example = "Sara")]
    pub first_name: String,
    #[serde(default)]
    #[schema(example = "Khan")]
    pub last_name: String,
    #[schema(example = "Physics teacher")]
    pub job_title: Option<String>,
    pub campus_id: Option<Uuid>,
    /// The department's campus is used when `campus_id` is omitted.
    pub department_id: Option<Uuid>,
    /// Overrides the generated username.
    pub username: Option<String>,
    /// Required unless the staff template has an email pattern.
    pub email: Option<String>,
    #[serde(default)]
    pub roles: Vec<AssignmentBody>,
    /// Email the sign-in details to the new account's address.
    #[serde(default)]
    pub send_credentials: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedStaff {
    pub staff: StaffMember,
    /// Shown only in this response; the user must replace it at first login.
    pub temporary_password: String,
    /// The sign-in details were emailed to the account.
    pub credentials_sent: bool,
}

/// Creates a staff account with a generated ID, username and temporary password.
#[utoipa::path(
    post,
    path = "/v1/staff",
    tag = "people",
    security(("bearer" = [])),
    request_body = CreateStaffBody,
    responses(
        (status = 201, description = "Created", body = CreatedStaff),
        (status = 403, description = "Missing user.manage there, or assigning a role beyond your permissions", body = ProblemDetails),
        (status = 409, description = "Email address or username already used", body = ProblemDetails),
        (status = 422, description = "Invalid input, or a value the template needs is missing", body = ProblemDetails)
    )
)]
async fn create_staff(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<CreateStaffBody>,
) -> Result<(StatusCode, Json<CreatedStaff>), ApiError> {
    let temporary_password = accounts::temporary_password();
    let password_hash = accounts::hash_password(temporary_password.clone()).await?;

    let mut tx = access.db().begin().await?;
    let templates = accounts::load_patterns(&mut tx, Subject::Staff)
        .await?
        .parse()?;
    let input = NewStaff {
        first_name: &body.first_name,
        last_name: &body.last_name,
        job_title: body.job_title.as_deref(),
        campus_id: body.campus_id,
        department_id: body.department_id,
        username: body.username.as_deref(),
        email: body.email.as_deref(),
        roles: &body.roles,
    };
    let staff = insert_staff(&access, &mut tx, &templates, &input, password_hash).await?;
    tx.commit().await?;
    let credentials_sent = body.send_credentials
        && credentials::send_to_user(
            &state,
            &access.user.tenant,
            staff.user_id,
            &temporary_password,
            Occasion::NewAccount,
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedStaff {
            staff,
            temporary_password,
            credentials_sent,
        }),
    ))
}

/// A staff account to create, from the API or a CSV row.
pub struct NewStaff<'a> {
    pub first_name: &'a str,
    pub last_name: &'a str,
    pub job_title: Option<&'a str>,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    pub username: Option<&'a str>,
    pub email: Option<&'a str>,
    pub roles: &'a [AssignmentBody],
}

/// Validates the input, checks the caller may create the account and assign
/// its roles, generates its identifiers and inserts it, all inside `conn`'s
/// transaction.
pub async fn insert_staff(
    access: &Access,
    conn: &mut PgConnection,
    templates: &Templates,
    input: &NewStaff<'_>,
    password_hash: String,
) -> Result<StaffMember, ApiError> {
    let (first_name, last_name) = accounts::normalise_names(input.first_name, input.last_name)?;
    let job_title = normalise_job_title(input.job_title)?;
    let placement =
        accounts::resolve_units(&mut *conn, input.campus_id, input.department_id).await?;
    access.require(keys::USER_MANAGE, &placement)?;
    let mut roles = Vec::with_capacity(input.roles.len());
    for role in input.roles {
        roles.push(assignments::check_assignable(access, &mut *conn, role).await?);
    }

    let generated = accounts::generate(
        &mut *conn,
        Subject::Staff,
        templates,
        &Person {
            first_name: &first_name,
            last_name: &last_name,
            campus_id: placement.campus,
            department_id: placement.department,
            program_id: None,
        },
        &Overrides {
            username: input.username,
            email: input.email,
        },
        Mode::Allocate,
    )
    .await?;
    let email = generated.email.clone().ok_or_else(|| {
        ApiError::Unprocessable(
            "Enter an email address, or add an email pattern to the staff template".into(),
        )
    })?;

    let user_id = new_id();
    sqlx::query(
        "INSERT INTO users (id, email, display_name, password_hash, username, must_change_password) \
         VALUES ($1, $2, $3, $4, $5, true)",
    )
    .bind(user_id)
    .bind(&email)
    .bind(display_name(&first_name, &last_name))
    .bind(password_hash)
    .bind(&generated.username)
    .execute(&mut *conn)
    .await
    .map_err(accounts::account_conflict)?;
    sqlx::query(
        "INSERT INTO staff (user_id, staff_id, first_name, last_name, job_title, campus_id, department_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(user_id)
    .bind(&generated.id)
    .bind(&first_name)
    .bind(&last_name)
    .bind(&job_title)
    .bind(placement.campus)
    .bind(placement.department)
    .execute(&mut *conn)
    .await
    .map_err(accounts::account_conflict)?;
    let mut assigned = Vec::with_capacity(roles.len());
    for role in &roles {
        assigned.push(assignments::insert(&mut *conn, user_id, role).await?);
    }
    audit::record(
        &mut *conn,
        access.user_id(),
        "staff.created",
        "user",
        &user_id.to_string(),
        json!({
            "staff_id": generated.id,
            "username": generated.username,
            "email": email,
            "roles": assigned,
        }),
    )
    .await?;
    fetch_member(&mut *conn, user_id).await
}

#[utoipa::path(
    get,
    path = "/v1/staff/{id}",
    tag = "people",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 200, description = "Staff member", body = StaffMember),
        (status = 403, description = "Missing user.view there", body = ProblemDetails),
        (status = 404, description = "No such staff member", body = ProblemDetails)
    )
)]
async fn get_staff(
    access: Access,
    Path(user_id): Path<Uuid>,
) -> Result<Json<StaffMember>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let member = fetch_member(&mut conn, user_id).await?;
    access.require(keys::USER_VIEW, &member_resource(&member))?;
    Ok(Json(member))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateStaffBody {
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    pub job_title: Option<String>,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
}

/// Updates names, job title and placement. IDs and usernames don't change.
#[utoipa::path(
    patch,
    path = "/v1/staff/{id}",
    tag = "people",
    security(("bearer" = [])),
    request_body = UpdateStaffBody,
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 200, description = "Updated", body = StaffMember),
        (status = 403, description = "Missing user.manage where the member is or moves to", body = ProblemDetails),
        (status = 404, description = "No such staff member", body = ProblemDetails),
        (status = 422, description = "Invalid input", body = ProblemDetails)
    )
)]
async fn update_staff(
    access: Access,
    Path(user_id): Path<Uuid>,
    Json(body): Json<UpdateStaffBody>,
) -> Result<Json<StaffMember>, ApiError> {
    let (first_name, last_name) = accounts::normalise_names(&body.first_name, &body.last_name)?;
    let job_title = normalise_job_title(body.job_title.as_deref())?;

    let mut tx = access.db().begin().await?;
    let current = fetch_member(&mut tx, user_id).await?;
    access.require(keys::USER_MANAGE, &member_resource(&current))?;
    let placement = accounts::resolve_units(&mut tx, body.campus_id, body.department_id).await?;
    access.require(keys::USER_MANAGE, &placement)?;

    sqlx::query(
        "UPDATE staff SET first_name = $2, last_name = $3, job_title = $4, campus_id = $5, \
         department_id = $6, updated_at = now() WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(&first_name)
    .bind(&last_name)
    .bind(&job_title)
    .bind(placement.campus)
    .bind(placement.department)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE users SET display_name = $2, updated_at = now() WHERE id = $1")
        .bind(user_id)
        .bind(display_name(&first_name, &last_name))
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "staff.updated",
        "user",
        &user_id.to_string(),
        json!({
            "first_name": first_name,
            "last_name": last_name,
            "job_title": job_title,
            "campus_id": placement.campus,
            "department_id": placement.department,
        }),
    )
    .await?;
    let member = fetch_member(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(Json(member))
}

/// Fails unless the caller may manage this account: `user.manage` where it
/// sits, and every permission it holds, so nobody can take over an account
/// with more access than their own.
pub(crate) async fn check_manageable(
    access: &Access,
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let resource = accounts::account_resource(&mut *conn, user_id).await?;
    access.require(keys::USER_MANAGE, &resource)?;
    let target = authz::load_assigned_grants(&mut *conn, user_id).await?;
    if !mlms_rbac::covers_all(&access.grants, &target) {
        return Err(ApiError::Forbidden(
            "You can't manage an account that has permissions you don't have".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StatusBody {
    /// `active` or `suspended`.
    #[schema(example = "suspended")]
    pub status: String,
}

/// Suspends or reactivates an account. Suspension signs the account out everywhere at once.
#[utoipa::path(
    post,
    path = "/v1/users/{id}/status",
    tag = "people",
    security(("bearer" = [])),
    request_body = StatusBody,
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 204, description = "Status set"),
        (status = 403, description = "Missing user.manage, or the account has permissions you lack", body = ProblemDetails),
        (status = 404, description = "No such account", body = ProblemDetails),
        (status = 409, description = "Your own account", body = ProblemDetails)
    )
)]
async fn set_status(
    access: Access,
    Path(user_id): Path<Uuid>,
    Json(body): Json<StatusBody>,
) -> Result<StatusCode, ApiError> {
    let action = match body.status.as_str() {
        "active" => "user.reactivated",
        "suspended" => "user.suspended",
        _ => {
            return Err(ApiError::Unprocessable(
                "status must be active or suspended".into(),
            ));
        }
    };
    if user_id == access.user_id() {
        return Err(ApiError::Conflict(
            "You can't change the status of your own account".into(),
        ));
    }

    let mut tx = access.db().begin().await?;
    check_manageable(&access, &mut tx, user_id).await?;
    let updated = sqlx::query(
        "UPDATE users SET status = $2, updated_at = now() WHERE id = $1 AND status <> $2",
    )
    .bind(user_id)
    .bind(&body.status)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() > 0 {
        if body.status == "suspended" {
            sessions::revoke_all(&mut tx, user_id, RevokeReason::Suspended, None).await?;
        }
        audit::record(
            &mut tx,
            access.user_id(),
            action,
            "user",
            &user_id.to_string(),
            json!({}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TemporaryPassword {
    /// Shown only in this response; the user must replace it at next login.
    pub temporary_password: String,
    /// The new password was emailed to the account.
    pub credentials_sent: bool,
}

#[utoipa::path(
    post,
    path = "/v1/users/{id}/reset-password",
    tag = "people",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id"), SendCredentialsQuery),
    responses(
        (status = 200, description = "New temporary password", body = TemporaryPassword),
        (status = 403, description = "Missing user.manage, or the account has permissions you lack", body = ProblemDetails),
        (status = 404, description = "No such account", body = ProblemDetails),
        (status = 409, description = "Your own account; change your password instead", body = ProblemDetails)
    )
)]
async fn reset_password(
    State(state): State<AppState>,
    access: Access,
    Path(user_id): Path<Uuid>,
    Query(query): Query<SendCredentialsQuery>,
) -> Result<Json<TemporaryPassword>, ApiError> {
    if user_id == access.user_id() {
        return Err(ApiError::Conflict(
            "Change your own password instead of resetting it".into(),
        ));
    }
    let temporary_password = accounts::temporary_password();
    let password_hash = accounts::hash_password(temporary_password.clone()).await?;

    let mut tx = access.db().begin().await?;
    check_manageable(&access, &mut tx, user_id).await?;
    sqlx::query(
        "UPDATE users SET password_hash = $2, must_change_password = true, updated_at = now() \
         WHERE id = $1",
    )
    .bind(user_id)
    .bind(password_hash)
    .execute(&mut *tx)
    .await?;
    sessions::revoke_all(&mut tx, user_id, RevokeReason::PasswordReset, None).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "user.password_reset",
        "user",
        &user_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    let credentials_sent = query.send_credentials
        && credentials::send_to_user(
            &state,
            &access.user.tenant,
            user_id,
            &temporary_password,
            Occasion::PasswordReset,
        )
        .await?;
    Ok(Json(TemporaryPassword {
        temporary_password,
        credentials_sent,
    }))
}
