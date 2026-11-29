//! An organisation's admission portal (docs/plans/0001-signup-admissions-mail.md
//! §5): the public page applicants see (content, dates, programs, form
//! questions, announcements), and the staff side that edits it. Editing
//! needs `admissions.review`, the same people who run admissions.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::programs::Program;
use crate::students::is_calendar_date;
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(public_portal))
        .routes(routes!(get_settings, put_settings))
        .routes(routes!(list_fields, create_field))
        .routes(routes!(update_field, delete_field))
        .routes(routes!(list_announcements, create_announcement))
        .routes(routes!(delete_announcement))
}

fn require_review(access: &Access) -> Result<(), ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)
}

/// Whether applications are accepted right now: the portal is open, and
/// today (in the database's clock) is within its dates when it has them.
pub async fn accepting_applications(conn: &mut PgConnection) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT is_open AND (opens_on IS NULL OR opens_on <= current_date) \
         AND (closes_on IS NULL OR closes_on >= current_date) FROM admission_portal",
    )
    .fetch_one(&mut *conn)
    .await?)
}

/// Whether the old anonymous application endpoint is turned off.
pub async fn requires_account(conn: &mut PgConnection) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT require_account FROM admission_portal")
            .fetch_one(&mut *conn)
            .await?,
    )
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct FormField {
    pub id: Uuid,
    pub label: String,
    /// Shown under the question.
    pub help_text: Option<String>,
    /// `text`, `textarea`, `number`, `date`, `select` or `checkbox`.
    pub field_type: String,
    /// Only for `select`.
    pub options: Option<Vec<String>>,
    pub required: bool,
    /// Asked only for this program; `null` for every program.
    pub program_id: Option<Uuid>,
    pub position: i32,
}

const FIELD_COLUMNS: &str =
    "id, label, help_text, field_type, options, required, program_id, position";

/// Every question, in display order.
pub async fn form_fields(conn: &mut PgConnection) -> Result<Vec<FormField>, ApiError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FIELD_COLUMNS} FROM admission_form_fields ORDER BY position, created_at"
    )))
    .fetch_all(&mut *conn)
    .await?)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PortalAnnouncement {
    pub id: Uuid,
    pub title: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PortalContent {
    pub headline: Option<String>,
    pub intro: Option<String>,
    pub requirements: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    /// `YYYY-MM-DD`.
    pub opens_on: Option<String>,
    pub closes_on: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PublicPortal {
    pub organization_name: String,
    pub organization_slug: String,
    /// Applications are accepted right now.
    pub accepting_applications: bool,
    #[serde(flatten)]
    pub content: PortalContent,
    pub programs: Vec<Program>,
    pub form_fields: Vec<FormField>,
    /// Newest first, at most 20.
    pub announcements: Vec<PortalAnnouncement>,
    /// Applicants may sign up with a development fake inbox here.
    pub fake_email_available: bool,
}

const CONTENT_COLUMNS: &str = "headline, intro, requirements, contact_email, contact_phone, \
    to_char(opens_on, 'YYYY-MM-DD') AS opens_on, to_char(closes_on, 'YYYY-MM-DD') AS closes_on";

/// The organisation's public admission portal page.
#[utoipa::path(
    get,
    path = "/v1/public/admission-portal",
    tag = "admissions",
    responses((status = 200, description = "The portal", body = PublicPortal))
)]
async fn public_portal(
    State(state): State<AppState>,
    tenant: Tenant,
) -> Result<Json<PublicPortal>, ApiError> {
    let mut conn = tenant.db.acquire().await?;
    let content: PortalContent = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CONTENT_COLUMNS} FROM admission_portal"
    )))
    .fetch_one(&mut *conn)
    .await?;
    let accepting_applications = accepting_applications(&mut conn).await?;
    let programs =
        sqlx::query_as("SELECT id, code, name, department_id FROM programs ORDER BY name")
            .fetch_all(&mut *conn)
            .await?;
    let form_fields = form_fields(&mut conn).await?;
    let announcements = sqlx::query_as(
        "SELECT id, title, body, to_json(created_at) #>> '{}' AS created_at \
         FROM portal_announcements ORDER BY created_at DESC LIMIT 20",
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(PublicPortal {
        organization_name: tenant.record.name.clone(),
        organization_slug: tenant.record.context.slug.clone(),
        accepting_applications,
        content,
        programs,
        form_fields,
        announcements,
        fake_email_available: state.fake_mail.is_some(),
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PortalSettings {
    pub is_open: bool,
    /// Refuse the old anonymous application endpoint.
    pub require_account: bool,
    /// Whether applications are accepted right now (open, and within dates).
    pub accepting_applications: bool,
    #[serde(flatten)]
    pub content: PortalContent,
    pub updated_at: String,
}

async fn settings(conn: &mut PgConnection) -> Result<PortalSettings, ApiError> {
    let (is_open, require_account, updated_at): (bool, bool, String) = sqlx::query_as(
        "SELECT is_open, require_account, to_json(updated_at) #>> '{}' FROM admission_portal",
    )
    .fetch_one(&mut *conn)
    .await?;
    let content = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CONTENT_COLUMNS} FROM admission_portal"
    )))
    .fetch_one(&mut *conn)
    .await?;
    Ok(PortalSettings {
        is_open,
        require_account,
        accepting_applications: accepting_applications(conn).await?,
        content,
        updated_at,
    })
}

/// The portal's settings, for editing.
#[utoipa::path(
    get,
    path = "/v1/admission-portal",
    tag = "admissions",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Settings", body = PortalSettings),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn get_settings(access: Access) -> Result<Json<PortalSettings>, ApiError> {
    require_review(&access)?;
    let mut conn = access.db().acquire().await?;
    Ok(Json(settings(&mut conn).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PortalSettingsBody {
    pub is_open: bool,
    pub require_account: bool,
    pub headline: Option<String>,
    pub intro: Option<String>,
    pub requirements: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    pub opens_on: Option<String>,
    pub closes_on: Option<String>,
}

fn optional_text(value: Option<&str>, field: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(text) = value.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > max {
        return Err(ApiError::Unprocessable(format!(
            "{field} can be at most {max} characters"
        )));
    }
    Ok(Some(text.to_owned()))
}

fn optional_date(value: Option<&str>, field: &str) -> Result<Option<String>, ApiError> {
    match value.map(str::trim).filter(|d| !d.is_empty()) {
        None => Ok(None),
        Some(date) if is_calendar_date(date) => Ok(Some(date.to_owned())),
        Some(_) => Err(ApiError::Unprocessable(format!("{field} uses YYYY-MM-DD"))),
    }
}

/// Saves the portal's settings and content.
#[utoipa::path(
    put,
    path = "/v1/admission-portal",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = PortalSettingsBody,
    responses(
        (status = 200, description = "Saved", body = PortalSettings),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 422, description = "Invalid text, email or dates", body = ProblemDetails)
    )
)]
async fn put_settings(
    access: Access,
    Json(body): Json<PortalSettingsBody>,
) -> Result<Json<PortalSettings>, ApiError> {
    require_review(&access)?;
    let headline = optional_text(body.headline.as_deref(), "headline", 200)?;
    let intro = optional_text(body.intro.as_deref(), "intro", 10_000)?;
    let requirements = optional_text(body.requirements.as_deref(), "requirements", 10_000)?;
    let contact_email = body
        .contact_email
        .as_deref()
        .filter(|e| !e.trim().is_empty())
        .map(crate::accounts::normalise_email)
        .transpose()?;
    let contact_phone = crate::students::normalise_phone(body.contact_phone.as_deref())?;
    let opens_on = optional_date(body.opens_on.as_deref(), "opens_on")?;
    let closes_on = optional_date(body.closes_on.as_deref(), "closes_on")?;
    if let (Some(opens), Some(closes)) = (&opens_on, &closes_on)
        && closes < opens
    {
        return Err(ApiError::Unprocessable(
            "closes_on must be on or after opens_on".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    sqlx::query(
        "UPDATE admission_portal SET is_open = $1, require_account = $2, headline = $3, \
         intro = $4, requirements = $5, contact_email = $6, contact_phone = $7, \
         opens_on = $8::date, closes_on = $9::date, updated_at = now(), updated_by = $10",
    )
    .bind(body.is_open)
    .bind(body.require_account)
    .bind(&headline)
    .bind(&intro)
    .bind(&requirements)
    .bind(&contact_email)
    .bind(&contact_phone)
    .bind(&opens_on)
    .bind(&closes_on)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "admission_portal.updated",
        "admission_portal",
        "portal",
        json!({ "is_open": body.is_open, "require_account": body.require_account }),
    )
    .await?;
    let saved = settings(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(saved))
}

/// The application form's questions, in display order.
#[utoipa::path(
    get,
    path = "/v1/admission-form-fields",
    tag = "admissions",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Questions", body = [FormField]),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn list_fields(access: Access) -> Result<Json<Vec<FormField>>, ApiError> {
    require_review(&access)?;
    let mut conn = access.db().acquire().await?;
    Ok(Json(form_fields(&mut conn).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct FieldBody {
    pub label: String,
    pub help_text: Option<String>,
    /// `text`, `textarea`, `number`, `date`, `select` or `checkbox`. Fixed
    /// once created (answers already given were for that type).
    pub field_type: Option<String>,
    /// 2+ choices, for `select` only.
    pub options: Option<Vec<String>>,
    #[serde(default)]
    pub required: bool,
    /// Ask only for this program; omit for every program.
    pub program_id: Option<Uuid>,
    pub position: Option<i32>,
}

struct ValidField {
    label: String,
    help_text: Option<String>,
    options: Option<Vec<String>>,
}

fn validate_field(body: &FieldBody, field_type: &str) -> Result<ValidField, ApiError> {
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Questions must be 1–200 characters".into(),
        ));
    }
    let help_text = optional_text(body.help_text.as_deref(), "help_text", 500)?;
    let options = match field_type {
        "text" | "textarea" | "number" | "date" | "checkbox" => None,
        "select" => {
            let options: Vec<String> = body
                .options
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|o| o.trim().to_owned())
                .filter(|o| !o.is_empty())
                .collect();
            if options.len() < 2 {
                return Err(ApiError::Unprocessable(
                    "A choice question needs at least two options".into(),
                ));
            }
            Some(options)
        }
        other => {
            return Err(ApiError::Unprocessable(format!(
                "Unknown field_type: {other}"
            )));
        }
    };
    Ok(ValidField {
        label: label.to_owned(),
        help_text,
        options,
    })
}

async fn check_program(conn: &mut PgConnection, program_id: Option<Uuid>) -> Result<(), ApiError> {
    if let Some(id) = program_id {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM programs WHERE id = $1)")
                .bind(id)
                .fetch_one(&mut *conn)
                .await?;
        if !exists {
            return Err(ApiError::Unprocessable("No such program".into()));
        }
    }
    Ok(())
}

async fn fetch_field(conn: &mut PgConnection, id: Uuid) -> Result<FormField, ApiError> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FIELD_COLUMNS} FROM admission_form_fields WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such question".into()))
}

/// Adds a question to the application form.
#[utoipa::path(
    post,
    path = "/v1/admission-form-fields",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = FieldBody,
    responses(
        (status = 201, description = "Added", body = FormField),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 422, description = "Invalid question", body = ProblemDetails)
    )
)]
async fn create_field(
    access: Access,
    Json(body): Json<FieldBody>,
) -> Result<(StatusCode, Json<FormField>), ApiError> {
    require_review(&access)?;
    let field_type = body.field_type.clone().unwrap_or_else(|| "text".into());
    let valid = validate_field(&body, &field_type)?;
    let mut tx = access.db().begin().await?;
    check_program(&mut tx, body.program_id).await?;
    let position = match body.position {
        Some(position) => position,
        None => {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM admission_form_fields")
                .fetch_one(&mut *tx)
                .await? as i32
        }
    };
    let id = new_id();
    sqlx::query(
        "INSERT INTO admission_form_fields \
         (id, label, help_text, field_type, options, required, program_id, position) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(&valid.label)
    .bind(&valid.help_text)
    .bind(&field_type)
    .bind(&valid.options)
    .bind(body.required)
    .bind(body.program_id)
    .bind(position)
    .execute(&mut *tx)
    .await?;
    let field = fetch_field(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(field)))
}

/// Edits a question (its type stays as created).
#[utoipa::path(
    patch,
    path = "/v1/admission-form-fields/{id}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Question id")),
    request_body = FieldBody,
    responses(
        (status = 200, description = "Saved", body = FormField),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such question", body = ProblemDetails),
        (status = 422, description = "Invalid question", body = ProblemDetails)
    )
)]
async fn update_field(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<FieldBody>,
) -> Result<Json<FormField>, ApiError> {
    require_review(&access)?;
    let mut tx = access.db().begin().await?;
    let existing = fetch_field(&mut tx, id).await?;
    let valid = validate_field(&body, &existing.field_type)?;
    check_program(&mut tx, body.program_id).await?;
    sqlx::query(
        "UPDATE admission_form_fields SET label = $2, help_text = $3, options = $4, \
         required = $5, program_id = $6, position = $7, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&valid.label)
    .bind(&valid.help_text)
    .bind(&valid.options)
    .bind(body.required)
    .bind(body.program_id)
    .bind(body.position.unwrap_or(existing.position))
    .execute(&mut *tx)
    .await?;
    let field = fetch_field(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(field))
}

/// Removes a question. Answers already given keep their copy of it.
#[utoipa::path(
    delete,
    path = "/v1/admission-form-fields/{id}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Question id")),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such question", body = ProblemDetails)
    )
)]
async fn delete_field(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    require_review(&access)?;
    let deleted = sqlx::query("DELETE FROM admission_form_fields WHERE id = $1")
        .bind(id)
        .execute(access.db())
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such question".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Every portal announcement, newest first.
#[utoipa::path(
    get,
    path = "/v1/portal-announcements",
    tag = "admissions",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Announcements", body = [PortalAnnouncement]),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn list_announcements(access: Access) -> Result<Json<Vec<PortalAnnouncement>>, ApiError> {
    require_review(&access)?;
    Ok(Json(
        sqlx::query_as(
            "SELECT id, title, body, to_json(created_at) #>> '{}' AS created_at \
             FROM portal_announcements ORDER BY created_at DESC",
        )
        .fetch_all(access.db())
        .await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PortalAnnouncementBody {
    pub title: String,
    pub body: String,
}

/// Posts an announcement on the public portal.
#[utoipa::path(
    post,
    path = "/v1/portal-announcements",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = PortalAnnouncementBody,
    responses(
        (status = 201, description = "Posted", body = PortalAnnouncement),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 422, description = "Title 1–200 or body 1–10,000 characters", body = ProblemDetails)
    )
)]
async fn create_announcement(
    access: Access,
    Json(body): Json<PortalAnnouncementBody>,
) -> Result<(StatusCode, Json<PortalAnnouncement>), ApiError> {
    require_review(&access)?;
    let title = body.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    let text = body.body.trim();
    if text.is_empty() || text.chars().count() > 10_000 {
        return Err(ApiError::Unprocessable(
            "The body must be 1–10,000 characters".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let id = new_id();
    let announcement: PortalAnnouncement = sqlx::query_as(
        "INSERT INTO portal_announcements (id, title, body, created_by) VALUES ($1, $2, $3, $4) \
         RETURNING id, title, body, to_json(created_at) #>> '{}' AS created_at",
    )
    .bind(id)
    .bind(title)
    .bind(text)
    .bind(access.user_id())
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "portal_announcement.created",
        "portal_announcement",
        &id.to_string(),
        json!({ "title": title }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(announcement)))
}

/// Takes an announcement off the portal.
#[utoipa::path(
    delete,
    path = "/v1/portal-announcements/{id}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Announcement id")),
    responses(
        (status = 204, description = "Removed"),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such announcement", body = ProblemDetails)
    )
)]
async fn delete_announcement(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    require_review(&access)?;
    let deleted = sqlx::query("DELETE FROM portal_announcements WHERE id = $1")
        .bind(id)
        .execute(access.db())
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such announcement".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}
